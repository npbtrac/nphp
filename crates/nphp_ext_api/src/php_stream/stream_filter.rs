//! Stream filters, ported from php-src's `main/streams/filter.c`,
//! `ext/standard/filters.c` and `ext/standard/user_filters.c` (as PHP
//! 8.5.13 has them).
//!
//! A stream has a read chain and a write chain of filters. Data goes
//! through a chain as a brigade of buckets: each filter takes the buckets
//! of its input brigade and puts what it makes in its output brigade,
//! which becomes the next filter's input. A filter says what happened:
//!
//! - [`FILTER_PASS_ON`]: the output brigade has data for the next one;
//! - [`FILTER_FEED_ME`]: it needs more input before it gives anything;
//! - [`FILTER_FATAL_ERROR`]: the stream is broken.
//!
//! The built-in filters are `string.rot13`, `string.toupper`,
//! `string.tolower`, `convert.*` (base64 and quoted-printable), `consumed`
//! and `dechunk`. An extension adds its own filters (zlib's `zlib.*`,
//! iconv's `convert.iconv.*`) as [`NativeFilter`]s, through its
//! module's `stream_filter_items`. A user filter is a `php_user_filter` subclass registered
//! with `stream_filter_register()`: its `filter($in, $out, &$consumed,
//! $closing)` method gets the brigades as "userfilter.bucket brigade"
//! resources and moves `StreamBucket` objects between them.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::{Rc, Weak};

use nphp_runtime::{ObjectHandle, PhpReference, PhpString, PhpValue, ResourceHandle};

use crate::{NativeContext, NativeContextShortcut};

use super::{PhpStream, SEEK_SET, StreamState};

/// The type name of a filter's resource (`stream_filter_append()`).
pub const FILTER_RESOURCE_TYPE: &str = "stream filter";
/// The type name of a brigade a user filter gets.
pub const BRIGADE_RESOURCE_TYPE: &str = "userfilter.bucket brigade";
/// The type name of a bucket (`StreamBucket::$bucket`).
pub const BUCKET_RESOURCE_TYPE: &str = "userfilter.bucket";

/// `PSFS_PASS_ON`, `PSFS_FEED_ME` and `PSFS_ERR_FATAL`.
pub const FILTER_PASS_ON: i64 = 2;
pub const FILTER_FEED_ME: i64 = 1;
pub const FILTER_FATAL_ERROR: i64 = 0;

/// `PSFS_FLAG_NORMAL`, `PSFS_FLAG_FLUSH_INC` and `PSFS_FLAG_FLUSH_CLOSE`.
pub const FILTER_FLAG_NORMAL: i64 = 0;
pub const FILTER_FLAG_FLUSH_INC: i64 = 1;
pub const FILTER_FLAG_FLUSH_CLOSE: i64 = 2;

/// `STREAM_FILTER_READ`, `STREAM_FILTER_WRITE` and `STREAM_FILTER_ALL`.
pub const FILTER_CHAIN_READ: i64 = 1;
pub const FILTER_CHAIN_WRITE: i64 = 2;
pub const FILTER_CHAIN_ALL: i64 = 3;

/// The built-in filters, in the order `stream_get_filters()` lists them
/// (php-src's `standard_filters`).
const BUILTIN_FILTER_NAMES: &[&str] = &[
    "string.rot13",
    "string.toupper",
    "string.tolower",
    "convert.*",
    "consumed",
    "dechunk",
];

/// A filter an extension makes (php-src's `php_stream_filter_ops`): it
/// takes the buckets of the input brigade, puts what it makes on the
/// output brigade, adds what it took to `consumed_total`, and says what
/// happened ([`FILTER_PASS_ON`], ...). Dropping it frees it (php-src's
/// `dtor`).
pub trait NativeFilter {
    fn run_native_filter(
        &mut self,
        native_context: &mut dyn NativeContext,
        input_brigade: &Rc<BucketBrigade>,
        output_brigade: &Rc<BucketBrigade>,
        consumed_total: &mut usize,
        filter_flags: i64,
    ) -> i64;
}

/// php-src's `php_stream_filter_factory`: makes the filter of a name (the
/// whole name, `zlib.inflate`, for a pattern `zlib.*`) with its
/// parameters, or `None` (after its own warnings) when it can't.
pub type NativeFilterMaker =
    fn(&mut dyn NativeContext, &[u8], Option<&PhpValue>) -> Option<Box<dyn NativeFilter>>;

/// A filter name or pattern (`zlib.*`) an extension registers, and what
/// makes its filters (php-src's `php_stream_filter_register_factory()`).
pub struct NativeFilterEntry {
    pub filter_pattern: &'static str,
    pub create_filter: NativeFilterMaker,
}

/// A piece of data going through a chain (php-src's `php_stream_bucket`).
pub struct FilterBucket {
    pub bucket_bytes: RefCell<Vec<u8>>,
    /// The brigade the bucket is on, if any.
    owner_brigade: RefCell<Weak<BucketBrigade>>,
}

/// An ordered list of buckets (php-src's `php_stream_bucket_brigade`).
#[derive(Default)]
pub struct BucketBrigade {
    bucket_items: RefCell<VecDeque<Rc<FilterBucket>>>,
}

/// A filter on a stream's chain (php-src's `php_stream_filter`); a
/// "stream filter" resource holds it.
pub struct StreamFilter {
    filter_kind: RefCell<FilterKind>,
    /// The "stream filter" resource `stream_filter_append()` gave for it;
    /// the filter keeps it alive while it is on its chain, as php-src does.
    filter_resource: RefCell<Option<ResourceHandle>>,
    /// The stream whose chain it is on.
    owner_stream: RefCell<Weak<PhpStream>>,
    is_read_chain: Cell<bool>,
}

/// The extensions' filters and the user filters `stream_filter_register()`
/// added, in the request's stream registry.
#[derive(Default)]
pub struct FilterRegistry {
    /// The extensions' filter patterns, in the order they were loaded;
    /// `stream_get_filters()` lists them first, as php-src's extensions
    /// register theirs before the standard ones.
    native_filter_items: Vec<(Vec<u8>, NativeFilterMaker)>,
    /// Filter name => class name, in the order they were registered.
    user_filter_items: Vec<(Vec<u8>, PhpString)>,
}

/// What `stream_filter_append()` and the others should do with a filter
/// name.
enum FilterFactory {
    ExtensionMaker(NativeFilterMaker),
    BuiltinFactory,
    UserFactory,
}

enum FilterKind {
    StringRot13,
    StringToUpper,
    StringToLower,
    ConvertFilter(Box<ConvertFilter>),
    ConsumedFilter(ConsumedState),
    DechunkFilter(DechunkState),
    NativeFilter(Box<dyn NativeFilter>),
    UserFilter(ObjectHandle),
    /// Taken off its chain: its object is gone.
    RemovedFilter,
}

impl FilterBucket {
    pub fn create_bucket(bucket_bytes: Vec<u8>) -> Rc<FilterBucket> {
        Rc::new(FilterBucket {
            bucket_bytes: RefCell::new(bucket_bytes),
            owner_brigade: RefCell::new(Weak::new()),
        })
    }

    /// Takes the bucket off its brigade (php-src's
    /// `php_stream_bucket_unlink()`).
    pub fn unlink_bucket(self: &Rc<Self>) {
        let owner_brigade = std::mem::take(&mut *self.owner_brigade.borrow_mut());
        if let Some(owner_brigade) = owner_brigade.upgrade() {
            owner_brigade
                .bucket_items
                .borrow_mut()
                .retain(|bucket_item| !Rc::ptr_eq(bucket_item, self));
        }
    }

    fn get_byte_count(&self) -> usize {
        self.bucket_bytes.borrow().len()
    }
}

impl BucketBrigade {
    pub fn create_brigade() -> Rc<BucketBrigade> {
        Rc::new(BucketBrigade::default())
    }

    /// Puts the bucket at the end, off the brigade it was on.
    pub fn append_bucket(self: &Rc<Self>, filter_bucket: Rc<FilterBucket>) {
        filter_bucket.unlink_bucket();
        *filter_bucket.owner_brigade.borrow_mut() = Rc::downgrade(self);
        self.bucket_items.borrow_mut().push_back(filter_bucket);
    }

    /// Puts the bucket at the start, off the brigade it was on.
    pub fn prepend_bucket(self: &Rc<Self>, filter_bucket: Rc<FilterBucket>) {
        filter_bucket.unlink_bucket();
        *filter_bucket.owner_brigade.borrow_mut() = Rc::downgrade(self);
        self.bucket_items.borrow_mut().push_front(filter_bucket);
    }

    /// Takes the first bucket off (php-src's
    /// `php_stream_bucket_make_writeable(brigade->head)`).
    pub fn take_head_bucket(&self) -> Option<Rc<FilterBucket>> {
        let filter_bucket = self.bucket_items.borrow_mut().pop_front()?;
        *filter_bucket.owner_brigade.borrow_mut() = Weak::new();
        Some(filter_bucket)
    }

    pub fn is_empty_brigade(&self) -> bool {
        self.bucket_items.borrow().is_empty()
    }

    /// Takes every bucket off.
    fn clear_brigade(&self) {
        while self.take_head_bucket().is_some() {}
    }

    fn get_byte_count(&self) -> usize {
        self.bucket_items
            .borrow()
            .iter()
            .map(|filter_bucket| filter_bucket.get_byte_count())
            .sum()
    }

    /// Takes every bucket off, joining their bytes.
    fn take_all_bytes(&self) -> Vec<u8> {
        let mut joined_bytes = Vec::new();
        while let Some(filter_bucket) = self.take_head_bucket() {
            joined_bytes.extend_from_slice(&filter_bucket.bucket_bytes.borrow());
        }
        joined_bytes
    }

    /// Takes every bucket off, each with its bytes.
    fn take_bucket_items(&self) -> Vec<Vec<u8>> {
        let mut byte_items = Vec::new();
        while let Some(filter_bucket) = self.take_head_bucket() {
            byte_items.push(filter_bucket.bucket_bytes.take());
        }
        byte_items
    }
}

impl StreamFilter {
    /// The stream whose chain the filter is on, while it is on one.
    pub fn find_owner_stream(&self) -> Option<Rc<PhpStream>> {
        self.owner_stream.borrow().upgrade()
    }

    pub fn is_read_filter(&self) -> bool {
        self.is_read_chain.get()
    }

    /// Gives the filter its resource, which it keeps alive.
    pub fn set_filter_resource(&self, filter_resource: ResourceHandle) {
        *self.filter_resource.borrow_mut() = Some(filter_resource);
    }

    /// Puts the filter on a stream's chain.
    pub(super) fn attach_filter(&self, owner_stream: Weak<PhpStream>, is_read_chain: bool) {
        *self.owner_stream.borrow_mut() = owner_stream;
        self.is_read_chain.set(is_read_chain);
    }

    /// Takes the filter off its chain for good (php-src's
    /// `php_stream_filter_remove(filter, 1)`): its resource is closed and
    /// a user filter's `onClose()` runs.
    pub(super) fn dispose_filter(&self, native_context: &mut dyn NativeContext) {
        *self.owner_stream.borrow_mut() = Weak::new();
        if let Some(filter_resource) = self.filter_resource.borrow_mut().take() {
            filter_resource.close_resource();
        }
        let filter_object = match &*self.filter_kind.borrow() {
            FilterKind::UserFilter(filter_object) => Some(filter_object.clone()),
            _ => None,
        };
        if let Some(filter_object) = filter_object {
            if native_context.has_method(&filter_object, "onclose")
                && let Err(native_error) =
                    native_context.call_method(&filter_object, "onClose", Vec::new())
            {
                native_context.keep_pending_error(native_error);
            }
            *self.filter_kind.borrow_mut() = FilterKind::RemovedFilter;
        }
    }

    /// Takes the filter off its chain without running PHP code, for a
    /// stream freed where no code can run.
    pub(super) fn abandon_filter(&self) {
        *self.owner_stream.borrow_mut() = Weak::new();
        if let Some(filter_resource) = self.filter_resource.borrow_mut().take() {
            filter_resource.close_resource();
        }
    }

    /// Runs the filter (php-src's `fops->filter`): what happened
    /// ([`FILTER_PASS_ON`], ...).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn run_filter(
        &self,
        native_context: &mut dyn NativeContext,
        stream_state: &mut StreamState,
        input_brigade: &Rc<BucketBrigade>,
        output_brigade: &Rc<BucketBrigade>,
        consumed_count: Option<&mut i64>,
        filter_flags: i64,
    ) -> i64 {
        let user_object = match &*self.filter_kind.borrow() {
            FilterKind::UserFilter(filter_object) => Some(filter_object.clone()),
            _ => None,
        };
        if let Some(filter_object) = user_object {
            return run_user_filter(
                native_context,
                stream_state,
                &filter_object,
                input_brigade,
                output_brigade,
                consumed_count,
                filter_flags,
            );
        }
        let Ok(mut kind_guard) = self.filter_kind.try_borrow_mut() else {
            return FILTER_FATAL_ERROR;
        };
        let mut total_consumed = 0;
        let filter_status = match &mut *kind_guard {
            FilterKind::StringRot13 => map_bucket_bytes(
                input_brigade,
                output_brigade,
                &mut total_consumed,
                |byte_value| match byte_value {
                    b'a'..=b'z' => (byte_value - b'a' + 13) % 26 + b'a',
                    b'A'..=b'Z' => (byte_value - b'A' + 13) % 26 + b'A',
                    _ => byte_value,
                },
            ),
            FilterKind::StringToUpper => map_bucket_bytes(
                input_brigade,
                output_brigade,
                &mut total_consumed,
                |byte_value| byte_value.to_ascii_uppercase(),
            ),
            FilterKind::StringToLower => map_bucket_bytes(
                input_brigade,
                output_brigade,
                &mut total_consumed,
                |byte_value| byte_value.to_ascii_lowercase(),
            ),
            FilterKind::ConvertFilter(convert_filter) => convert_filter.run_convert_filter(
                native_context,
                input_brigade,
                output_brigade,
                &mut total_consumed,
                filter_flags,
            ),
            FilterKind::NativeFilter(native_filter) => native_filter.run_native_filter(
                native_context,
                input_brigade,
                output_brigade,
                &mut total_consumed,
                filter_flags,
            ),
            FilterKind::ConsumedFilter(consumed_state) => {
                if consumed_state.start_offset.is_none() {
                    consumed_state.start_offset = Some(stream_state.stream_position);
                }
                while let Some(filter_bucket) = input_brigade.take_head_bucket() {
                    total_consumed += filter_bucket.get_byte_count();
                    output_brigade.append_bucket(filter_bucket);
                }
                if filter_flags & FILTER_FLAG_FLUSH_CLOSE != 0 {
                    let seek_target = consumed_state.start_offset.unwrap_or(0)
                        + consumed_state.consumed_total as i64;
                    let mut notice_items = Vec::new();
                    stream_state.seek_stream(
                        native_context,
                        seek_target,
                        SEEK_SET,
                        &mut notice_items,
                    );
                    super::report_notice_items(native_context, notice_items);
                }
                consumed_state.consumed_total += total_consumed;
                FILTER_PASS_ON
            }
            FilterKind::DechunkFilter(dechunk_state) => {
                while let Some(filter_bucket) = input_brigade.take_head_bucket() {
                    {
                        let mut bucket_bytes = filter_bucket.bucket_bytes.borrow_mut();
                        total_consumed += bucket_bytes.len();
                        let kept_length = dechunk_state.dechunk_bytes(&mut bucket_bytes);
                        bucket_bytes.truncate(kept_length);
                    }
                    output_brigade.append_bucket(filter_bucket);
                }
                FILTER_PASS_ON
            }
            FilterKind::UserFilter(_) | FilterKind::RemovedFilter => FILTER_FATAL_ERROR,
        };
        if let Some(consumed_count) = consumed_count {
            *consumed_count = total_consumed as i64;
        }
        filter_status
    }
}

impl FilterRegistry {
    /// The names `stream_get_filters()` lists.
    pub fn collect_filter_names(&self) -> Vec<Vec<u8>> {
        self.native_filter_items
            .iter()
            .map(|(filter_name, _)| filter_name.clone())
            .chain(
                BUILTIN_FILTER_NAMES
                    .iter()
                    .map(|filter_name| filter_name.as_bytes().to_vec()),
            )
            .chain(
                self.user_filter_items
                    .iter()
                    .map(|(filter_name, _)| filter_name.clone()),
            )
            .collect()
    }

    /// `stream_filter_register()`: false when the name is taken.
    pub fn register_user_filter(&mut self, filter_name: &[u8], class_name: PhpString) -> bool {
        if self.find_factory(filter_name).is_some() {
            return false;
        }
        self.user_filter_items
            .push((filter_name.to_vec(), class_name));
        true
    }

    /// An extension's filter name or pattern (php-src's
    /// `php_stream_filter_register_factory()`): false when the name is
    /// taken.
    pub fn register_native_filter(&mut self, native_entry: &NativeFilterEntry) -> bool {
        let filter_name = native_entry.filter_pattern.as_bytes();
        if self.find_factory(filter_name).is_some() {
            return false;
        }
        self.native_filter_items
            .push((filter_name.to_vec(), native_entry.create_filter));
        true
    }

    fn find_factory(&self, filter_name: &[u8]) -> Option<FilterFactory> {
        if let Some((_, create_filter)) = self
            .native_filter_items
            .iter()
            .find(|(registered_name, _)| registered_name == filter_name)
        {
            return Some(FilterFactory::ExtensionMaker(*create_filter));
        }
        if BUILTIN_FILTER_NAMES
            .iter()
            .any(|builtin_name| builtin_name.as_bytes() == filter_name)
        {
            return Some(FilterFactory::BuiltinFactory);
        }
        self.find_user_class(filter_name)
            .map(|_| FilterFactory::UserFactory)
    }

    fn find_user_class(&self, filter_name: &[u8]) -> Option<&PhpString> {
        self.user_filter_items
            .iter()
            .find(|(registered_name, _)| registered_name == filter_name)
            .map(|(_, class_name)| class_name)
    }

    /// The class of a user filter name, trying `a.b.*` then `a.*` (php-src's
    /// `user_filter_factory_create()`).
    fn find_wildcard_class(&self, filter_name: &[u8]) -> Option<PhpString> {
        if let Some(class_name) = self.find_user_class(filter_name) {
            return Some(class_name.clone());
        }
        let mut wildcard_name = filter_name.to_vec();
        while let Some(period_index) = wildcard_name
            .iter()
            .rposition(|byte_value| *byte_value == b'.')
        {
            wildcard_name.truncate(period_index + 1);
            wildcard_name.push(b'*');
            if let Some(class_name) = self.find_user_class(&wildcard_name) {
                return Some(class_name.clone());
            }
            wildcard_name.truncate(period_index);
        }
        None
    }
}

/// php-src's `php_stream_filter_create()`: the filter of that name, or
/// `None` after a warning ("Unable to locate filter ...").
pub fn create_stream_filter(
    native_context: &mut dyn NativeContext,
    filter_name: &[u8],
    filter_params: Option<&PhpValue>,
) -> Option<Rc<StreamFilter>> {
    let mut found_factory = read_filter_registry(native_context).find_factory(filter_name);
    let mut created_kind = None;
    if let Some(filter_factory) = &found_factory {
        created_kind =
            create_filter_kind(native_context, filter_factory, filter_name, filter_params);
    } else if filter_name.contains(&b'.') {
        let mut wildcard_name = filter_name.to_vec();
        while let Some(period_index) = wildcard_name
            .iter()
            .rposition(|byte_value| *byte_value == b'.')
        {
            wildcard_name.truncate(period_index + 1);
            wildcard_name.push(b'*');
            found_factory = read_filter_registry(native_context).find_factory(&wildcard_name);
            if let Some(filter_factory) = &found_factory {
                created_kind =
                    create_filter_kind(native_context, filter_factory, filter_name, filter_params);
            }
            if created_kind.is_some() {
                break;
            }
            wildcard_name.truncate(period_index);
        }
    }
    match created_kind {
        Some(filter_kind) => Some(Rc::new(StreamFilter {
            filter_kind: RefCell::new(filter_kind),
            filter_resource: RefCell::new(None),
            owner_stream: RefCell::new(Weak::new()),
            is_read_chain: Cell::new(false),
        })),
        None => {
            let name_text = String::from_utf8_lossy(filter_name);
            if found_factory.is_none() {
                native_context.report_warning(&format!("Unable to locate filter \"{name_text}\""));
            } else {
                native_context.report_warning(&format!(
                    "Unable to create or locate filter \"{name_text}\""
                ));
            }
            None
        }
    }
}

/// The user filters (`stream_filter_register()`).
pub fn read_filter_registry(native_context: &mut dyn NativeContext) -> &mut FilterRegistry {
    &mut super::read_stream_registry(native_context).filter_registry
}

fn create_filter_kind(
    native_context: &mut dyn NativeContext,
    filter_factory: &FilterFactory,
    filter_name: &[u8],
    filter_params: Option<&PhpValue>,
) -> Option<FilterKind> {
    match filter_factory {
        FilterFactory::ExtensionMaker(create_filter) => {
            create_filter(native_context, filter_name, filter_params).map(FilterKind::NativeFilter)
        }
        FilterFactory::UserFactory => {
            create_user_filter(native_context, filter_name, filter_params)
                .map(FilterKind::UserFilter)
        }
        FilterFactory::BuiltinFactory => {
            let lower_name = filter_name.to_ascii_lowercase();
            match filter_name {
                b"string.rot13" => Some(FilterKind::StringRot13),
                b"string.toupper" => Some(FilterKind::StringToUpper),
                b"string.tolower" => Some(FilterKind::StringToLower),
                _ if lower_name == b"consumed" => Some(FilterKind::ConsumedFilter(ConsumedState {
                    consumed_total: 0,
                    start_offset: None,
                })),
                _ if lower_name == b"dechunk" => {
                    Some(FilterKind::DechunkFilter(DechunkState::default()))
                }
                _ => {
                    ConvertFilter::create_convert_filter(native_context, filter_name, filter_params)
                        .map(|convert_filter| FilterKind::ConvertFilter(Box::new(convert_filter)))
                }
            }
        }
    }
}

/// php-src's `user_filter_factory_create()`: an object of the registered
/// class, with `$filtername` and `$params`, whose `onCreate()` didn't
/// return false.
fn create_user_filter(
    native_context: &mut dyn NativeContext,
    filter_name: &[u8],
    filter_params: Option<&PhpValue>,
) -> Option<ObjectHandle> {
    let class_name = read_filter_registry(native_context).find_wildcard_class(filter_name)?;
    let class_text = class_name.convert_to_lossy_text();
    if native_context.find_class_name(&class_text, true).is_none() {
        native_context.report_warning(&format!(
            "User-filter \"{}\" requires class \"{class_text}\", but that class is not defined",
            String::from_utf8_lossy(filter_name)
        ));
        return None;
    }
    let filter_object = match native_context.create_bare_object(&class_text) {
        Ok(filter_object) => filter_object,
        Err(native_error) => {
            native_context.keep_pending_error(native_error);
            return None;
        }
    };
    let object_class = filter_object.get_class_name();
    let engine_inspector = native_context.get_engine_inspector();
    let mut property_items = vec![(
        b"filtername".as_slice(),
        PhpValue::String(PhpString::from(filter_name)),
    )];
    property_items.push((
        b"params".as_slice(),
        filter_params.cloned().unwrap_or(PhpValue::Null),
    ));
    for (property_name, property_value) in property_items {
        if let Err(native_error) = engine_inspector.write_scoped_property(
            &filter_object,
            object_class.get_byte_slice(),
            property_name,
            property_value,
            false,
        ) {
            native_context.keep_pending_error(native_error);
            return None;
        }
    }
    if native_context.has_method(&filter_object, "oncreate") {
        match native_context.call_method(&filter_object, "onCreate", Vec::new()) {
            Ok(PhpValue::Bool(false)) => return None,
            Ok(_) => {}
            Err(native_error) => native_context.keep_pending_error(native_error),
        }
    }
    Some(filter_object)
}

/// php-src's `userfilter_filter()`: `$this->stream` is the stream while
/// `filter($in, $out, &$consumed, $closing)` runs.
fn run_user_filter(
    native_context: &mut dyn NativeContext,
    stream_state: &StreamState,
    filter_object: &ObjectHandle,
    input_brigade: &Rc<BucketBrigade>,
    output_brigade: &Rc<BucketBrigade>,
    consumed_count: Option<&mut i64>,
    filter_flags: i64,
) -> i64 {
    let object_class = filter_object.get_class_name();
    let stream_property = PhpString::from(b"stream".as_slice());
    let has_stream_property = filter_object.read_property(&stream_property).is_some();
    if has_stream_property {
        let stream_value = stream_state
            .own_resource
            .upgrade_handle()
            .filter(|resource_handle| !resource_handle.is_closed())
            .map(PhpValue::Resource)
            .unwrap_or(PhpValue::Null);
        if let Err(native_error) = native_context.get_engine_inspector().write_scoped_property(
            filter_object,
            object_class.get_byte_slice(),
            b"stream",
            stream_value,
            false,
        ) {
            native_context.keep_pending_error(native_error);
            if !input_brigade.is_empty_brigade() {
                native_context
                    .report_warning("Unprocessed filter buckets remaining on input brigade");
            }
            return FILTER_FATAL_ERROR;
        }
    }
    let input_resource =
        ResourceHandle::create_resource(BRIGADE_RESOURCE_TYPE, input_brigade.clone());
    let output_resource =
        ResourceHandle::create_resource(BRIGADE_RESOURCE_TYPE, output_brigade.clone());
    let consumed_reference = PhpReference::create_reference(match &consumed_count {
        Some(consumed_count) => PhpValue::Int(**consumed_count),
        None => PhpValue::Null,
    });
    let call_result = native_context.call_method(
        filter_object,
        "filter",
        vec![
            PhpValue::Resource(input_resource),
            PhpValue::Resource(output_resource),
            PhpValue::Reference(consumed_reference.clone()),
            PhpValue::Bool(filter_flags & FILTER_FLAG_FLUSH_CLOSE != 0),
        ],
    );
    let filter_status = match call_result {
        Ok(return_value) => native_context.convert_to_int(&return_value),
        Err(native_error) => {
            native_context.keep_pending_error(native_error);
            FILTER_FATAL_ERROR
        }
    };
    if let Some(consumed_count) = consumed_count {
        *consumed_count = native_context.convert_to_int(&consumed_reference.get_value());
    }
    if !input_brigade.is_empty_brigade() {
        native_context.report_warning("Unprocessed filter buckets remaining on input brigade");
    }
    if has_stream_property {
        let _ = native_context.get_engine_inspector().write_scoped_property(
            filter_object,
            object_class.get_byte_slice(),
            b"stream",
            PhpValue::Null,
            false,
        );
    }
    filter_status
}

/// The string filters: each input bucket, changed byte by byte, goes to
/// the output.
fn map_bucket_bytes(
    input_brigade: &Rc<BucketBrigade>,
    output_brigade: &Rc<BucketBrigade>,
    total_consumed: &mut usize,
    map_byte: impl Fn(u8) -> u8,
) -> i64 {
    while let Some(filter_bucket) = input_brigade.take_head_bucket() {
        {
            let mut bucket_bytes = filter_bucket.bucket_bytes.borrow_mut();
            for byte_value in bucket_bytes.iter_mut() {
                *byte_value = map_byte(*byte_value);
            }
            *total_consumed += bucket_bytes.len();
        }
        output_brigade.append_bucket(filter_bucket);
    }
    FILTER_PASS_ON
}

/// Runs `filter_items` over `input_brigade` (php-src's loops in
/// `_php_stream_fill_read_buffer()` and `_php_stream_write_filtered()`):
/// after a filter passes data on, its output brigade becomes the input
/// and a new, empty brigade the output. The first filter's consumed count
/// goes to `first_consumed`. Returns the last filter's status.
#[allow(clippy::too_many_arguments)]
pub(super) fn run_filter_chain(
    native_context: &mut dyn NativeContext,
    stream_state: &mut StreamState,
    filter_items: &[Rc<StreamFilter>],
    input_brigade: &mut Rc<BucketBrigade>,
    output_brigade: &mut Rc<BucketBrigade>,
    mut first_consumed: Option<&mut i64>,
    filter_flags: i64,
) -> i64 {
    let mut filter_status = FILTER_FATAL_ERROR;
    for (filter_index, stream_filter) in filter_items.iter().enumerate() {
        let consumed_count = if filter_index == 0 {
            first_consumed.as_deref_mut()
        } else {
            None
        };
        filter_status = stream_filter.run_filter(
            native_context,
            stream_state,
            input_brigade,
            output_brigade,
            consumed_count,
            filter_flags,
        );
        if filter_status != FILTER_PASS_ON {
            break;
        }
        std::mem::swap(input_brigade, output_brigade);
        *output_brigade = BucketBrigade::create_brigade();
    }
    filter_status
}

impl StreamState {
    /// The filtered branch of php-src's `_php_stream_fill_read_buffer()`:
    /// reads chunks through the read chain until `wanted_length` bytes
    /// (at most a chunk) are buffered or the end is reached. False when
    /// the read failed or a filter broke the stream.
    pub(super) fn fill_filtered_buffer(
        &mut self,
        native_context: &mut dyn NativeContext,
        wanted_length: usize,
        notice_items: &mut Vec<super::StreamNotice>,
    ) -> bool {
        let chunk_size = self.chunk_size.max(1);
        let to_read_now = wanted_length.min(chunk_size);
        let filter_items = std::mem::take(&mut self.read_filter_items);
        let mut input_brigade = BucketBrigade::create_brigade();
        let mut output_brigade = BucketBrigade::create_brigade();
        let mut fill_result = true;
        while !self.is_eof && self.get_buffered_count() < to_read_now {
            let mut chunk_bytes = vec![0; chunk_size];
            let read_result = self.read_backend(native_context, &mut chunk_bytes, notice_items);
            let filter_flags = match read_result {
                None if self.get_buffered_count() == 0 => {
                    fill_result = false;
                    break;
                }
                Some(read_count) if read_count > 0 => {
                    chunk_bytes.truncate(read_count);
                    input_brigade.append_bucket(FilterBucket::create_bucket(chunk_bytes));
                    if self.is_eof {
                        FILTER_FLAG_FLUSH_CLOSE
                    } else {
                        FILTER_FLAG_NORMAL
                    }
                }
                _ if self.is_eof => FILTER_FLAG_FLUSH_CLOSE,
                _ => FILTER_FLAG_FLUSH_INC,
            };
            // A filter's warnings come in their place, between reads.
            super::report_notice_items(native_context, std::mem::take(notice_items));
            let filter_status = run_filter_chain(
                native_context,
                self,
                &filter_items,
                &mut input_brigade,
                &mut output_brigade,
                None,
                filter_flags,
            );
            match filter_status {
                FILTER_PASS_ON => {
                    if self.read_offset > 0 {
                        self.read_buffer.drain(..self.read_offset);
                        self.read_offset = 0;
                    }
                    let filtered_bytes = input_brigade.take_all_bytes();
                    self.read_buffer.extend_from_slice(&filtered_bytes);
                }
                FILTER_FEED_ME => output_brigade.clear_brigade(),
                FILTER_FATAL_ERROR => {
                    self.is_eof = true;
                    self.has_fatal_error = true;
                    fill_result = false;
                    break;
                }
                _ => {}
            }
            if !matches!(read_result, Some(read_count) if read_count > 0) {
                break;
            }
        }
        self.read_filter_items = filter_items;
        fill_result
    }

    /// php-src's `_php_stream_write_filtered()`: pushes `written_bytes`
    /// (nothing when flushing) through the write chain and writes what
    /// comes out. Returns what the first filter consumed; `None` when a
    /// filter failed or a write did (php-src's -1).
    pub(super) fn write_filtered(
        &mut self,
        native_context: &mut dyn NativeContext,
        written_bytes: Option<&[u8]>,
        filter_flags: i64,
        notice_items: &mut Vec<super::StreamNotice>,
    ) -> Option<i64> {
        let filter_items = std::mem::take(&mut self.write_filter_items);
        let mut input_brigade = BucketBrigade::create_brigade();
        let mut output_brigade = BucketBrigade::create_brigade();
        if let Some(written_bytes) = written_bytes {
            input_brigade.append_bucket(FilterBucket::create_bucket(written_bytes.to_vec()));
        }
        let mut consumed_count = 0;
        let filter_status = run_filter_chain(
            native_context,
            self,
            &filter_items,
            &mut input_brigade,
            &mut output_brigade,
            Some(&mut consumed_count),
            filter_flags,
        );
        let mut write_result = Some(consumed_count);
        match filter_status {
            FILTER_PASS_ON => {
                for bucket_bytes in input_brigade.take_bucket_items() {
                    if self
                        .write_buffer_bytes(native_context, &bucket_bytes, notice_items)
                        .is_none()
                    {
                        write_result = None;
                    }
                }
            }
            FILTER_FATAL_ERROR => write_result = None,
            _ => {}
        }
        self.write_filter_items = filter_items;
        write_result
    }

    /// php-src's `_php_stream_filter_flush()`: runs the chain from the
    /// filter at `filter_index` on with nothing new ("closing" for the
    /// first), then puts what comes out in the read buffer or writes it.
    /// False when a filter failed.
    pub(super) fn flush_from_filter(
        &mut self,
        native_context: &mut dyn NativeContext,
        is_read_chain: bool,
        filter_index: usize,
        notice_items: &mut Vec<super::StreamNotice>,
    ) -> bool {
        let filter_items = if is_read_chain {
            std::mem::take(&mut self.read_filter_items)
        } else {
            std::mem::take(&mut self.write_filter_items)
        };
        let mut input_brigade = BucketBrigade::create_brigade();
        let mut output_brigade = BucketBrigade::create_brigade();
        let mut filter_flags = FILTER_FLAG_FLUSH_CLOSE;
        let mut flush_result = None;
        for stream_filter in &filter_items[filter_index..] {
            let filter_status = stream_filter.run_filter(
                native_context,
                self,
                &input_brigade,
                &output_brigade,
                None,
                filter_flags,
            );
            if filter_status == FILTER_FEED_ME {
                flush_result = Some(true);
                break;
            }
            if filter_status == FILTER_FATAL_ERROR {
                flush_result = Some(false);
                break;
            }
            std::mem::swap(&mut input_brigade, &mut output_brigade);
            output_brigade = BucketBrigade::create_brigade();
            filter_flags = FILTER_FLAG_NORMAL;
        }
        if flush_result.is_none() && input_brigade.get_byte_count() > 0 {
            if is_read_chain {
                if self.read_offset > 0 {
                    self.read_buffer.drain(..self.read_offset);
                    self.read_offset = 0;
                }
                let flushed_bytes = input_brigade.take_all_bytes();
                self.read_buffer.extend_from_slice(&flushed_bytes);
            } else {
                for bucket_bytes in input_brigade.take_bucket_items() {
                    if let Some(written_count) =
                        self.write_backend(native_context, &bucket_bytes, notice_items)
                        && written_count > 0
                    {
                        self.stream_position += written_count as i64;
                    }
                }
            }
        }
        if is_read_chain {
            self.read_filter_items = filter_items;
        } else {
            self.write_filter_items = filter_items;
        }
        flush_result.unwrap_or(true)
    }

    /// php-src's `php_stream_filter_append_ex()` for a read filter: what
    /// is already buffered goes through the new filter. False (after a
    /// warning) when the filter failed.
    pub(super) fn filter_buffered_bytes(
        &mut self,
        native_context: &mut dyn NativeContext,
        stream_filter: &StreamFilter,
    ) -> bool {
        let buffered_count = self.get_buffered_count();
        if buffered_count == 0 {
            return true;
        }
        let input_brigade = BucketBrigade::create_brigade();
        let output_brigade = BucketBrigade::create_brigade();
        input_brigade.append_bucket(FilterBucket::create_bucket(
            self.read_buffer[self.read_offset..].to_vec(),
        ));
        let mut consumed_count = 0;
        let mut filter_status = stream_filter.run_filter(
            native_context,
            self,
            &input_brigade,
            &output_brigade,
            Some(&mut consumed_count),
            FILTER_FLAG_NORMAL,
        );
        if consumed_count < 0 || consumed_count as u64 > buffered_count as u64 {
            filter_status = FILTER_FATAL_ERROR;
        }
        match filter_status {
            FILTER_FATAL_ERROR => {
                native_context.report_warning("Filter failed to process pre-buffered data");
                return false;
            }
            FILTER_FEED_ME => {
                self.read_buffer.clear();
                self.read_offset = 0;
            }
            FILTER_PASS_ON => {
                self.read_buffer.clear();
                self.read_offset = 0;
                let filtered_bytes = output_brigade.take_all_bytes();
                self.read_buffer.extend_from_slice(&filtered_bytes);
            }
            _ => {}
        }
        true
    }
}

/// The `consumed` filter: counts what goes through, and seeks the stream
/// to where that ends when closing.
struct ConsumedState {
    consumed_total: usize,
    start_offset: Option<i64>,
}

/// The `dechunk` filter (HTTP chunked transfer encoding), php-src's
/// `php_dechunk()`.
#[derive(Default)]
struct DechunkState {
    chunk_size: usize,
    chunk_phase: ChunkPhase,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum ChunkPhase {
    #[default]
    SizeStart,
    SizeDigits,
    SizeExtension,
    SizeReturn,
    SizeNewline,
    ChunkBody,
    BodyReturn,
    BodyNewline,
    ChunkTrailer,
    ChunkError,
}

impl DechunkState {
    /// Decodes `buffer_bytes` in place; returns how many bytes it kept.
    fn dechunk_bytes(&mut self, buffer_bytes: &mut [u8]) -> usize {
        let end_index = buffer_bytes.len();
        let mut read_index = 0;
        let mut out_index = 0;
        while read_index < end_index {
            let mut current_phase = self.chunk_phase;
            // Each phase may fall through to the next, as in php-src.
            loop {
                match current_phase {
                    ChunkPhase::SizeStart | ChunkPhase::SizeDigits => {
                        if current_phase == ChunkPhase::SizeStart {
                            self.chunk_size = 0;
                        }
                        while read_index < end_index {
                            let digit_value = match buffer_bytes[read_index] {
                                digit_byte @ b'0'..=b'9' => (digit_byte - b'0') as usize,
                                digit_byte @ b'A'..=b'F' => (digit_byte - b'A' + 10) as usize,
                                digit_byte @ b'a'..=b'f' => (digit_byte - b'a' + 10) as usize,
                                _ if self.chunk_phase == ChunkPhase::SizeStart => {
                                    self.chunk_phase = ChunkPhase::ChunkError;
                                    break;
                                }
                                _ => {
                                    self.chunk_phase = ChunkPhase::SizeExtension;
                                    break;
                                }
                            };
                            if self.chunk_size > usize::MAX / 16 {
                                self.chunk_phase = ChunkPhase::ChunkError;
                                break;
                            }
                            self.chunk_size = self.chunk_size * 16 + digit_value;
                            self.chunk_phase = ChunkPhase::SizeDigits;
                            read_index += 1;
                        }
                        if self.chunk_phase == ChunkPhase::ChunkError {
                            break;
                        } else if read_index == end_index {
                            return out_index;
                        }
                        current_phase = ChunkPhase::SizeExtension;
                    }
                    ChunkPhase::SizeExtension => {
                        while read_index < end_index
                            && buffer_bytes[read_index] != b'\r'
                            && buffer_bytes[read_index] != b'\n'
                        {
                            read_index += 1;
                        }
                        if read_index == end_index {
                            return out_index;
                        }
                        current_phase = ChunkPhase::SizeReturn;
                    }
                    ChunkPhase::SizeReturn => {
                        if buffer_bytes[read_index] == b'\r' {
                            read_index += 1;
                            if read_index == end_index {
                                self.chunk_phase = ChunkPhase::SizeNewline;
                                return out_index;
                            }
                        }
                        current_phase = ChunkPhase::SizeNewline;
                    }
                    ChunkPhase::SizeNewline => {
                        if buffer_bytes[read_index] == b'\n' {
                            read_index += 1;
                            if self.chunk_size == 0 {
                                self.chunk_phase = ChunkPhase::ChunkTrailer;
                                break;
                            } else if read_index == end_index {
                                self.chunk_phase = ChunkPhase::ChunkBody;
                                return out_index;
                            }
                        } else {
                            self.chunk_phase = ChunkPhase::ChunkError;
                            break;
                        }
                        current_phase = ChunkPhase::ChunkBody;
                    }
                    ChunkPhase::ChunkBody => {
                        let left_count = end_index - read_index;
                        if left_count >= self.chunk_size {
                            buffer_bytes
                                .copy_within(read_index..read_index + self.chunk_size, out_index);
                            out_index += self.chunk_size;
                            read_index += self.chunk_size;
                            if read_index == end_index {
                                self.chunk_phase = ChunkPhase::BodyReturn;
                                return out_index;
                            }
                        } else {
                            buffer_bytes.copy_within(read_index..end_index, out_index);
                            self.chunk_size -= left_count;
                            self.chunk_phase = ChunkPhase::ChunkBody;
                            return out_index + left_count;
                        }
                        current_phase = ChunkPhase::BodyReturn;
                    }
                    ChunkPhase::BodyReturn => {
                        if buffer_bytes[read_index] == b'\r' {
                            read_index += 1;
                            if read_index == end_index {
                                self.chunk_phase = ChunkPhase::BodyNewline;
                                return out_index;
                            }
                        }
                        current_phase = ChunkPhase::BodyNewline;
                    }
                    ChunkPhase::BodyNewline => {
                        if buffer_bytes[read_index] == b'\n' {
                            read_index += 1;
                            self.chunk_phase = ChunkPhase::SizeStart;
                        } else {
                            self.chunk_phase = ChunkPhase::ChunkError;
                        }
                        break;
                    }
                    ChunkPhase::ChunkTrailer => {
                        read_index = end_index;
                        break;
                    }
                    ChunkPhase::ChunkError => {
                        buffer_bytes.copy_within(read_index..end_index, out_index);
                        return out_index + (end_index - read_index);
                    }
                }
            }
        }
        out_index
    }
}

/// php-src's `php_conv_err_t`, the outcomes a converter has.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ConvertOutcome {
    NoError,
    UnknownError,
    TooBig,
    InvalidSequence,
    UnexpectedEnd,
}

/// Where a converter writes: the bytes, and how much room is left in the
/// output buffer php-src gave it (which decides when it stops with
/// "too big" and starts again with a bigger one).
struct ConvertOutput<'a> {
    output_bytes: &'a mut Vec<u8>,
    room_left: usize,
}

impl ConvertOutput<'_> {
    fn push_byte(&mut self, byte_value: u8) {
        self.output_bytes.push(byte_value);
        self.room_left -= 1;
    }

    fn push_slice(&mut self, byte_slice: &[u8]) {
        self.output_bytes.extend_from_slice(byte_slice);
        self.room_left -= byte_slice.len();
    }
}

/// php-src's `php_convert_filter`: a `convert.*` filter.
struct ConvertFilter {
    filter_name: Vec<u8>,
    byte_converter: ByteConverter,
}

enum ByteConverter {
    Base64Encoder(Base64Encoder),
    Base64Decoder(Base64Decoder),
    QuotedEncoder(QuotedEncoder),
    QuotedDecoder(QuotedDecoder),
}

impl ConvertFilter {
    /// php-src's `strfilter_convert_create()` and `php_conv_open()`.
    fn create_convert_filter(
        native_context: &mut dyn NativeContext,
        filter_name: &[u8],
        filter_params: Option<&PhpValue>,
    ) -> Option<ConvertFilter> {
        let option_array = match filter_params {
            None => None,
            Some(PhpValue::Array(option_array)) => Some(option_array.clone()),
            Some(_) => {
                native_context.report_warning(&format!(
                    "Stream filter ({}): invalid filter parameter",
                    String::from_utf8_lossy(filter_name)
                ));
                return None;
            }
        };
        let period_index = filter_name
            .iter()
            .position(|byte_value| *byte_value == b'.')?;
        let mode_name = filter_name[period_index + 1..].to_ascii_lowercase();
        let read_option = |option_name: &str| {
            option_array.as_ref().and_then(|option_array| {
                option_array
                    .get_value(&nphp_runtime::ArrayKey::from(option_name))
                    .map(|option_value| option_value.resolve_reference())
            })
        };
        let read_line_options = |native_context: &mut dyn NativeContext| {
            let line_break = read_option("line-break-chars").map(|option_value| {
                native_context
                    .convert_to_string(&option_value)
                    .map(|option_text| option_text.get_byte_slice().to_vec())
                    .unwrap_or_default()
            });
            let line_length = read_option("line-length")
                .map(|option_value| native_context.convert_to_int(&option_value).max(0) as u32)
                .unwrap_or(0);
            let is_binary = read_option("binary")
                .is_some_and(|option_value| native_context.convert_to_bool(&option_value));
            let is_force_first = read_option("force-encode-first")
                .is_some_and(|option_value| native_context.convert_to_bool(&option_value));
            (line_break, line_length, is_binary, is_force_first)
        };
        let byte_converter = match mode_name.as_slice() {
            b"base64-encode" => {
                let (mut line_break, mut line_length, _, _) = if option_array.is_some() {
                    read_line_options(native_context)
                } else {
                    (None, 0, false, false)
                };
                if option_array.is_some() {
                    if line_length < 4 {
                        line_break = None;
                    } else if line_break.is_none() {
                        line_break = Some(b"\r\n".to_vec());
                    }
                }
                if line_break.is_none() {
                    line_length = 0;
                }
                ByteConverter::Base64Encoder(Base64Encoder {
                    line_break,
                    line_length,
                    line_room: line_length,
                    remainder_bytes: [0; 3],
                    remainder_length: 0,
                })
            }
            b"base64-decode" => ByteConverter::Base64Decoder(Base64Decoder::default()),
            b"quoted-printable-encode" => {
                let (mut line_break, mut line_length, is_binary, is_force_first) =
                    if option_array.is_some() {
                        read_line_options(native_context)
                    } else {
                        (None, 0, false, false)
                    };
                if option_array.is_some() {
                    if line_length < 4 {
                        line_break = None;
                    } else if line_break.is_none() {
                        line_break = Some(b"\r\n".to_vec());
                    }
                }
                if line_break.is_none() {
                    line_length = 0;
                }
                ByteConverter::QuotedEncoder(QuotedEncoder {
                    line_break,
                    line_length,
                    line_room: line_length,
                    is_binary,
                    is_force_first,
                    break_replay: 0,
                    break_matched: 0,
                })
            }
            b"quoted-printable-decode" => {
                let line_break = if option_array.is_some() {
                    read_option("line-break-chars").map(|option_value| {
                        native_context
                            .convert_to_string(&option_value)
                            .map(|option_text| option_text.get_byte_slice().to_vec())
                            .unwrap_or_default()
                    })
                } else {
                    None
                };
                ByteConverter::QuotedDecoder(QuotedDecoder {
                    line_break,
                    scan_phase: 0,
                    next_byte: 0,
                    break_replay: 0,
                    break_matched: 0,
                })
            }
            _ => return None,
        };
        Some(ConvertFilter {
            filter_name: filter_name.to_vec(),
            byte_converter,
        })
    }

    /// php-src's `strfilter_convert_filter()`.
    fn run_convert_filter(
        &mut self,
        native_context: &mut dyn NativeContext,
        input_brigade: &Rc<BucketBrigade>,
        output_brigade: &Rc<BucketBrigade>,
        total_consumed: &mut usize,
        filter_flags: i64,
    ) -> i64 {
        while let Some(filter_bucket) = input_brigade.take_head_bucket() {
            let bucket_bytes = filter_bucket.bucket_bytes.borrow().clone();
            if !self.convert_bucket(
                native_context,
                output_brigade,
                Some(&bucket_bytes),
                total_consumed,
            ) {
                return FILTER_FATAL_ERROR;
            }
        }
        if filter_flags & FILTER_FLAG_FLUSH_CLOSE != 0
            && !self.convert_bucket(native_context, output_brigade, None, total_consumed)
        {
            return FILTER_FATAL_ERROR;
        }
        FILTER_PASS_ON
    }

    /// php-src's `strfilter_convert_append_bucket()`: converts one input
    /// (or, with `None`, the end) into a new output bucket. False after a
    /// warning when the input is wrong.
    fn convert_bucket(
        &mut self,
        native_context: &mut dyn NativeContext,
        output_brigade: &Rc<BucketBrigade>,
        input_bytes: Option<&[u8]>,
        total_consumed: &mut usize,
    ) -> bool {
        let (initial_size, mut input_slice, mut input_left) = match input_bytes {
            Some(input_bytes) => (input_bytes.len(), input_bytes, input_bytes.len()),
            None => (64, [].as_slice(), 1),
        };
        let mut output_bytes = Vec::with_capacity(initial_size);
        let mut output_size = initial_size;
        let mut room_left = initial_size;
        while input_left > 0 {
            let mut convert_output = ConvertOutput {
                output_bytes: &mut output_bytes,
                room_left,
            };
            let convert_outcome = match input_bytes {
                Some(_) => self
                    .byte_converter
                    .convert_bytes(Some(&mut input_slice), &mut convert_output),
                None => self.byte_converter.convert_bytes(None, &mut convert_output),
            };
            room_left = convert_output.room_left;
            if input_bytes.is_some() {
                input_left = input_slice.len();
            }
            let failure_text = match convert_outcome {
                ConvertOutcome::InvalidSequence => "invalid byte sequence",
                // An unexpected end goes unreported: php-src's loop has no
                // case for it.
                ConvertOutcome::UnknownError => "unknown error",
                ConvertOutcome::TooBig => {
                    room_left += output_size;
                    output_size <<= 1;
                    continue;
                }
                _ => {
                    if input_bytes.is_none() {
                        input_left = 0;
                    }
                    continue;
                }
            };
            native_context.report_warning(&format!(
                "Stream filter ({}): {failure_text}",
                String::from_utf8_lossy(&self.filter_name)
            ));
            return false;
        }
        if !output_bytes.is_empty() {
            output_brigade.append_bucket(FilterBucket::create_bucket(output_bytes));
        }
        if let Some(input_bytes) = input_bytes {
            *total_consumed += input_bytes.len() - input_left;
        }
        true
    }
}

impl ByteConverter {
    /// Converts what it can of `input_slice` (moving its start), or
    /// finishes with `None`.
    fn convert_bytes(
        &mut self,
        input_slice: Option<&mut &[u8]>,
        convert_output: &mut ConvertOutput<'_>,
    ) -> ConvertOutcome {
        match self {
            ByteConverter::Base64Encoder(base64_encoder) => match input_slice {
                Some(input_slice) => base64_encoder.encode_bytes(input_slice, convert_output),
                None => base64_encoder.finish_encoding(convert_output),
            },
            ByteConverter::Base64Decoder(base64_decoder) => match input_slice {
                Some(input_slice) => base64_decoder.decode_bytes(input_slice, convert_output),
                None if base64_decoder.is_finished || base64_decoder.rest_width == 0 => {
                    ConvertOutcome::NoError
                }
                None => ConvertOutcome::UnexpectedEnd,
            },
            ByteConverter::QuotedEncoder(quoted_encoder) => match input_slice {
                Some(input_slice) => quoted_encoder.encode_bytes(input_slice, convert_output),
                None => ConvertOutcome::NoError,
            },
            ByteConverter::QuotedDecoder(quoted_decoder) => match input_slice {
                Some(input_slice) => quoted_decoder.decode_bytes(input_slice, convert_output),
                None if quoted_decoder.scan_phase != 0 => ConvertOutcome::UnexpectedEnd,
                None => ConvertOutcome::NoError,
            },
        }
    }
}

const BASE64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn encode_base64_digit(digit_value: u32) -> u8 {
    BASE64_ALPHABET[(digit_value & 0x3f) as usize]
}

/// php-src's `php_conv_base64_encode`.
struct Base64Encoder {
    line_break: Option<Vec<u8>>,
    line_length: u32,
    /// Room left on the current line (php-src's `line_ccnt`).
    line_room: u32,
    remainder_bytes: [u8; 3],
    remainder_length: usize,
}

impl Base64Encoder {
    /// Starts a new line when fewer than four characters fit; false when
    /// the line break doesn't fit in the output.
    fn break_line(&self, line_room: &mut u32, convert_output: &mut ConvertOutput<'_>) -> bool {
        if *line_room < 4
            && let Some(line_break) = &self.line_break
        {
            if convert_output.room_left < line_break.len() {
                return false;
            }
            convert_output.push_slice(line_break);
            *line_room = self.line_length;
        }
        true
    }

    fn push_quad(convert_output: &mut ConvertOutput<'_>, quad_bytes: [u8; 4]) {
        convert_output.push_slice(&quad_bytes);
    }

    fn encode_bytes(
        &mut self,
        input_slice: &mut &[u8],
        convert_output: &mut ConvertOutput<'_>,
    ) -> ConvertOutcome {
        let mut line_room = self.line_room;
        let mut convert_outcome = ConvertOutcome::NoError;
        'encode_input: {
            let (byte_0, byte_1) = (self.remainder_bytes[0], self.remainder_bytes[1]);
            match self.remainder_length {
                1 if input_slice.len() >= 2 => {
                    if !self.break_line(&mut line_room, convert_output) {
                        return ConvertOutcome::TooBig;
                    }
                    if convert_output.room_left < 4 {
                        convert_outcome = ConvertOutcome::TooBig;
                        break 'encode_input;
                    }
                    let (next_0, next_1) = (input_slice[0] as u32, input_slice[1] as u32);
                    Self::push_quad(
                        convert_output,
                        [
                            encode_base64_digit(byte_0 as u32 >> 2),
                            encode_base64_digit(((byte_0 << 4) as u32) | (next_0 >> 4)),
                            encode_base64_digit(((next_0 as u8) << 2) as u32 | (next_1 >> 6)),
                            encode_base64_digit(next_1),
                        ],
                    );
                    *input_slice = &input_slice[2..];
                    self.remainder_length = 0;
                    line_room = line_room.wrapping_sub(4);
                }
                2 if !input_slice.is_empty() => {
                    if !self.break_line(&mut line_room, convert_output) {
                        return ConvertOutcome::TooBig;
                    }
                    if convert_output.room_left < 4 {
                        convert_outcome = ConvertOutcome::TooBig;
                        break 'encode_input;
                    }
                    let next_0 = input_slice[0] as u32;
                    Self::push_quad(
                        convert_output,
                        [
                            encode_base64_digit(byte_0 as u32 >> 2),
                            encode_base64_digit(((byte_0 << 4) as u32) | (byte_1 as u32 >> 4)),
                            encode_base64_digit(((byte_1 << 2) as u32) | (next_0 >> 6)),
                            encode_base64_digit(next_0),
                        ],
                    );
                    *input_slice = &input_slice[1..];
                    self.remainder_length = 0;
                    line_room = line_room.wrapping_sub(4);
                }
                _ => {}
            }
            while input_slice.len() >= 3 {
                if !self.break_line(&mut line_room, convert_output) {
                    convert_outcome = ConvertOutcome::TooBig;
                    break 'encode_input;
                }
                if convert_output.room_left < 4 {
                    convert_outcome = ConvertOutcome::TooBig;
                    break 'encode_input;
                }
                let (byte_0, byte_1, byte_2) = (input_slice[0], input_slice[1], input_slice[2]);
                Self::push_quad(
                    convert_output,
                    [
                        encode_base64_digit(byte_0 as u32 >> 2),
                        encode_base64_digit(((byte_0 << 4) as u32) | (byte_1 as u32 >> 4)),
                        encode_base64_digit(((byte_1 << 2) as u32) | (byte_2 as u32 >> 6)),
                        encode_base64_digit(byte_2 as u32),
                    ],
                );
                *input_slice = &input_slice[3..];
                line_room = line_room.wrapping_sub(4);
            }
            for byte_value in input_slice.iter() {
                self.remainder_bytes[self.remainder_length] = *byte_value;
                self.remainder_length += 1;
            }
            *input_slice = &[];
        }
        self.line_room = line_room;
        convert_outcome
    }

    /// php-src's `php_conv_base64_encode_flush()`: the last bytes, padded.
    fn finish_encoding(&mut self, convert_output: &mut ConvertOutput<'_>) -> ConvertOutcome {
        let mut line_room = self.line_room;
        let (byte_0, byte_1) = (self.remainder_bytes[0], self.remainder_bytes[1]);
        let convert_outcome = match self.remainder_length {
            0 => ConvertOutcome::NoError,
            1 | 2 => {
                if !self.break_line(&mut line_room, convert_output) {
                    return ConvertOutcome::TooBig;
                }
                if convert_output.room_left < 4 {
                    ConvertOutcome::TooBig
                } else {
                    let quad_bytes = if self.remainder_length == 1 {
                        [
                            encode_base64_digit(byte_0 as u32 >> 2),
                            encode_base64_digit((byte_0 << 4) as u32),
                            b'=',
                            b'=',
                        ]
                    } else {
                        [
                            encode_base64_digit(byte_0 as u32 >> 2),
                            encode_base64_digit(((byte_0 << 4) as u32) | (byte_1 as u32 >> 4)),
                            encode_base64_digit((byte_1 << 2) as u32),
                            b'=',
                        ]
                    };
                    Self::push_quad(convert_output, quad_bytes);
                    self.remainder_length = 0;
                    line_room = line_room.wrapping_sub(4);
                    ConvertOutcome::NoError
                }
            }
            _ => ConvertOutcome::UnknownError,
        };
        self.line_room = line_room;
        convert_outcome
    }
}

/// php-src's `php_conv_base64_decode`.
#[derive(Default)]
struct Base64Decoder {
    /// Bits decoded but not yet output, and how many.
    rest_bits: u32,
    rest_width: u32,
    /// Set once `=` was seen (php-src's `ustat`).
    padding_state: u32,
    is_finished: bool,
}

fn decode_base64_digit(byte_value: u8) -> u32 {
    match byte_value {
        b'A'..=b'Z' => (byte_value - b'A') as u32,
        b'a'..=b'z' => (byte_value - b'a' + 26) as u32,
        b'0'..=b'9' => (byte_value - b'0' + 52) as u32,
        b'+' => 62,
        b'/' => 63,
        b'=' => 128,
        _ => 64,
    }
}

fn mask_low_bits(bit_count: u32) -> u32 {
    0xffff >> (16 - bit_count)
}

impl Base64Decoder {
    fn decode_bytes(
        &mut self,
        input_slice: &mut &[u8],
        convert_output: &mut ConvertOutput<'_>,
    ) -> ConvertOutcome {
        const PACK_WIDTH: u32 = 8;
        let mut convert_outcome = ConvertOutcome::NoError;
        let mut rest_bits = self.rest_bits;
        let mut rest_width = self.rest_width;
        let mut padding_state = self.padding_state;
        let mut pack_value: u32 = 0;
        let mut pack_room = PACK_WIDTH;
        loop {
            if pack_room >= rest_width {
                pack_room -= rest_width;
                pack_value |= rest_bits << pack_room;
                rest_width = 0;
            } else {
                rest_width -= pack_room;
                pack_value |= rest_bits >> rest_width;
                rest_bits &= mask_low_bits(rest_width);
                pack_room = 0;
            }
            if pack_room > 0 {
                let Some((&input_byte, rest_input)) = input_slice.split_first() else {
                    break;
                };
                *input_slice = rest_input;
                let digit_value = decode_base64_digit(input_byte);
                padding_state |= digit_value & 0x80;
                if digit_value & 0xc0 == 0 {
                    if padding_state != 0 {
                        convert_outcome = ConvertOutcome::InvalidSequence;
                        break;
                    }
                    if 6 <= pack_room {
                        pack_room -= 6;
                        pack_value |= digit_value << pack_room;
                        rest_bits = 0;
                    } else {
                        rest_width = 6 - pack_room;
                        pack_value |= digit_value >> rest_width;
                        rest_bits = digit_value & mask_low_bits(rest_width);
                        pack_room = 0;
                    }
                } else if padding_state != 0 {
                    if pack_room == 8 || pack_room == 2 {
                        convert_outcome = ConvertOutcome::InvalidSequence;
                        break;
                    }
                    self.is_finished = true;
                }
            }
            if (pack_room | padding_state) == 0 {
                if convert_output.room_left < 1 {
                    convert_outcome = ConvertOutcome::TooBig;
                    break;
                }
                convert_output.push_byte(pack_value as u8);
                pack_value = 0;
                pack_room = PACK_WIDTH;
            }
        }
        if rest_width >= pack_room {
            rest_bits |= pack_value << (rest_width - pack_room);
        } else {
            rest_bits |= pack_value >> (pack_room - rest_width);
        }
        rest_width += PACK_WIDTH - pack_room;
        self.rest_bits = rest_bits;
        self.rest_width = rest_width;
        self.padding_state = padding_state;
        convert_outcome
    }
}

const QUOTED_HEX_DIGITS: &[u8; 16] = b"0123456789ABCDEF";

/// php-src's `php_conv_qprint_encode`.
struct QuotedEncoder {
    line_break: Option<Vec<u8>>,
    line_length: u32,
    line_room: u32,
    is_binary: bool,
    is_force_first: bool,
    /// The part of a line break seen so far (`lb_cnt`), and how much of it
    /// was given back as ordinary bytes (`lb_ptr`).
    break_replay: usize,
    break_matched: usize,
}

impl QuotedEncoder {
    /// A soft line break ("=" then the line break) when the line is full.
    fn push_soft_break(&self, line_room: &mut u32, convert_output: &mut ConvertOutput<'_>) {
        let line_break = self.line_break.as_deref().unwrap_or_default();
        convert_output.push_byte(b'=');
        convert_output.push_slice(line_break);
        *line_room = self.line_length;
    }

    fn encode_bytes(
        &mut self,
        input_slice: &mut &[u8],
        convert_output: &mut ConvertOutput<'_>,
    ) -> ConvertOutcome {
        let mut convert_outcome = ConvertOutcome::NoError;
        let mut line_room = self.line_room;
        let mut break_replay = self.break_replay;
        let mut break_matched = self.break_matched;
        let mut trailing_count: u32 = 0;
        let line_break = self.line_break.clone();
        let break_length = line_break.as_ref().map_or(0, Vec::len);
        loop {
            if !self.is_binary
                && let Some(line_break) = &line_break
                && break_length > 0
                && let Some(&input_byte) = input_slice.first()
                && input_byte == line_break[break_matched]
            {
                break_matched += 1;
                if break_matched >= break_length {
                    if convert_output.room_left < break_matched {
                        break_matched -= 1;
                        convert_outcome = ConvertOutcome::TooBig;
                        break;
                    }
                    convert_output.push_slice(&line_break[..break_matched]);
                    line_room = self.line_length;
                    break_replay = 0;
                    break_matched = 0;
                }
                *input_slice = &input_slice[1..];
                continue;
            }
            if break_replay >= break_matched && input_slice.is_empty() {
                break;
            }
            let current_byte = if break_replay < break_matched {
                line_break
                    .as_ref()
                    .map_or(0, |line_break| line_break[break_replay])
            } else {
                input_slice[0]
            };
            let mut consume_byte = |input_slice: &mut &[u8]| {
                if break_replay < break_matched {
                    break_replay += 1;
                } else {
                    break_matched = 0;
                    break_replay = 0;
                    *input_slice = &input_slice[1..];
                }
            };
            if !self.is_binary
                && trailing_count == 0
                && (current_byte == b'\t' || current_byte == b' ')
            {
                if line_room < 2 && line_break.is_some() {
                    if convert_output.room_left < break_length + 1 {
                        convert_outcome = ConvertOutcome::TooBig;
                        break;
                    }
                    self.push_soft_break(&mut line_room, convert_output);
                } else {
                    if convert_output.room_left < 1 {
                        convert_outcome = ConvertOutcome::TooBig;
                        break;
                    }
                    // Whitespace before a line break is encoded.
                    if let Some(line_break) = &line_break {
                        let mut look_matched = 0;
                        trailing_count = 1;
                        let look_count = input_slice.len().saturating_sub(1);
                        for &look_byte in input_slice.iter().take(look_count) {
                            if look_byte == line_break[look_matched] {
                                look_matched += 1;
                                if look_matched >= break_length {
                                    break;
                                }
                            } else if look_matched != 0 || (look_byte != b'\t' && look_byte != b' ')
                            {
                                trailing_count = 0;
                                break;
                            } else {
                                trailing_count += 1;
                            }
                        }
                    }
                    if trailing_count == 0 {
                        convert_output.push_byte(current_byte);
                        line_room = line_room.wrapping_sub(1);
                        consume_byte(input_slice);
                    }
                }
            } else if (!self.is_force_first || line_room < self.line_length)
                && ((33..=60).contains(&current_byte) || (62..=126).contains(&current_byte))
            {
                if line_room < 2 && line_break.is_some() {
                    if convert_output.room_left < break_length + 1 {
                        convert_outcome = ConvertOutcome::TooBig;
                        break;
                    }
                    self.push_soft_break(&mut line_room, convert_output);
                }
                if convert_output.room_left < 1 {
                    convert_outcome = ConvertOutcome::TooBig;
                    break;
                }
                convert_output.push_byte(current_byte);
                line_room = line_room.wrapping_sub(1);
                consume_byte(input_slice);
            } else {
                if line_room < 4 && line_break.is_some() {
                    if convert_output.room_left < break_length + 1 {
                        convert_outcome = ConvertOutcome::TooBig;
                        break;
                    }
                    self.push_soft_break(&mut line_room, convert_output);
                }
                if convert_output.room_left < 3 {
                    convert_outcome = ConvertOutcome::TooBig;
                    break;
                }
                convert_output.push_slice(&[
                    b'=',
                    QUOTED_HEX_DIGITS[(current_byte >> 4) as usize],
                    QUOTED_HEX_DIGITS[(current_byte & 0x0f) as usize],
                ]);
                line_room = line_room.wrapping_sub(3);
                trailing_count = trailing_count.saturating_sub(1);
                consume_byte(input_slice);
            }
        }
        self.line_room = line_room;
        self.break_replay = break_replay;
        self.break_matched = break_matched;
        convert_outcome
    }
}

/// php-src's `php_conv_qprint_decode`.
struct QuotedDecoder {
    /// The line break of soft line breaks; without one, `\r\n`, `\n`
    /// and `\r` are all taken.
    line_break: Option<Vec<u8>>,
    scan_phase: u32,
    next_byte: u32,
    break_replay: usize,
    break_matched: usize,
}

impl QuotedDecoder {
    fn decode_bytes(
        &mut self,
        input_slice: &mut &[u8],
        convert_output: &mut ConvertOutput<'_>,
    ) -> ConvertOutcome {
        let mut convert_outcome = ConvertOutcome::NoError;
        let mut scan_phase = self.scan_phase;
        let mut next_byte = self.next_byte;
        let mut break_replay = self.break_replay;
        let mut break_matched = self.break_matched;
        let has_line_break = self.line_break.is_some();
        let line_break = self.line_break.clone().unwrap_or_default();
        let break_length = line_break.len();
        'decode_input: loop {
            match scan_phase {
                0 => {
                    let Some(&input_byte) = input_slice.first() else {
                        break 'decode_input;
                    };
                    if input_byte == b'=' {
                        scan_phase = 1;
                    } else {
                        if convert_output.room_left < 1 {
                            convert_outcome = ConvertOutcome::TooBig;
                            break 'decode_input;
                        }
                        convert_output.push_byte(input_byte);
                    }
                    *input_slice = &input_slice[1..];
                }
                1 | 2 => {
                    let Some(&input_byte) = input_slice.first() else {
                        break 'decode_input;
                    };
                    if scan_phase == 1 {
                        if input_byte == b' ' || input_byte == b'\t' {
                            scan_phase = 4;
                            *input_slice = &input_slice[1..];
                            continue;
                        } else if !has_line_break && break_matched == 0 && input_byte == b'\r' {
                            break_matched += 1;
                            scan_phase = 5;
                            *input_slice = &input_slice[1..];
                            continue;
                        } else if !has_line_break && break_matched == 0 && input_byte == b'\n' {
                            break_matched = 0;
                            break_replay = 0;
                            scan_phase = 0;
                            *input_slice = &input_slice[1..];
                            continue;
                        } else if break_matched < break_length
                            && input_byte == line_break[break_matched]
                        {
                            break_matched += 1;
                            scan_phase = 5;
                            *input_slice = &input_slice[1..];
                            continue;
                        }
                    }
                    let Some(digit_value) = (input_byte as char).to_digit(16) else {
                        convert_outcome = ConvertOutcome::InvalidSequence;
                        break 'decode_input;
                    };
                    next_byte = (next_byte << 4) | digit_value;
                    scan_phase += 1;
                    *input_slice = &input_slice[1..];
                    if scan_phase != 3 {
                        continue;
                    }
                    if convert_output.room_left < 1 {
                        convert_outcome = ConvertOutcome::TooBig;
                        break 'decode_input;
                    }
                    convert_output.push_byte(next_byte as u8);
                    scan_phase = 0;
                }
                3 => {
                    if convert_output.room_left < 1 {
                        convert_outcome = ConvertOutcome::TooBig;
                        break 'decode_input;
                    }
                    convert_output.push_byte(next_byte as u8);
                    scan_phase = 0;
                }
                4 => {
                    let Some(&input_byte) = input_slice.first() else {
                        break 'decode_input;
                    };
                    if break_matched < break_length && input_byte == line_break[break_matched] {
                        break_matched += 1;
                        scan_phase = 5;
                    } else if input_byte != b'\t' && input_byte != b' ' {
                        convert_outcome = ConvertOutcome::InvalidSequence;
                        break 'decode_input;
                    }
                    *input_slice = &input_slice[1..];
                }
                5 => {
                    let Some(&input_byte) = input_slice.first() else {
                        break 'decode_input;
                    };
                    if !has_line_break && break_matched == 1 && input_byte == b'\n' {
                        break_matched = 0;
                        break_replay = 0;
                        scan_phase = 0;
                        *input_slice = &input_slice[1..];
                    } else if (!has_line_break && break_matched > 0)
                        || break_matched >= break_length
                    {
                        // A soft line break (`\r` alone, without a line
                        // break given).
                        break_matched = 0;
                        break_replay = 0;
                        scan_phase = 0;
                    } else if input_byte == line_break[break_matched] {
                        break_matched += 1;
                        *input_slice = &input_slice[1..];
                    } else {
                        scan_phase = 6;
                    }
                }
                _ => {
                    if break_replay < break_matched {
                        if convert_output.room_left < 1 {
                            convert_outcome = ConvertOutcome::TooBig;
                            break 'decode_input;
                        }
                        convert_output.push_byte(line_break[break_replay]);
                        break_replay += 1;
                    } else {
                        scan_phase = 0;
                        break_matched = 0;
                        break_replay = 0;
                    }
                }
            }
        }
        self.scan_phase = scan_phase;
        self.next_byte = next_byte;
        self.break_replay = break_replay;
        self.break_matched = break_matched;
        convert_outcome
    }
}
