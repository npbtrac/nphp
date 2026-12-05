//! Running the cycle collector (`nphp_runtime::cycle_collector`) with the
//! destructors it needs: php-src's `zend_gc_collect_cycles()`,
//! `gc_collect_cycles()` and the collection that starts when the root
//! buffer is full.

use std::time::Instant;

use nphp_runtime::cycle_collector;

use super::{CallFrame, RaisedError, RunStop, ScriptRunner, TraceEntry};

impl ScriptRunner<'_> {
    /// Collects garbage cycles; returns how many values were freed and
    /// the exception the destructors left, if any. Garbage objects with
    /// destructors have them called first, then the collection runs once
    /// more to free them (php-src reruns once, not again).
    /// `resume_entry` is the stack trace entry of `gc_collect_cycles()`
    /// when it runs the collection, which the destructors' traces show.
    pub(super) fn run_cycle_collection(
        &mut self,
        resume_entry: Option<&TraceEntry>,
    ) -> (u32, Option<RaisedError>) {
        let mut total_count = 0;
        let mut did_rerun = false;
        let mut pending_error: Option<RaisedError> = None;
        // The objects whose destructor ran stay until the next pass looks
        // at them (php-src keeps them in the buffer): one that nothing
        // references any more is collected and counted then.
        let mut held_items = Vec::new();
        while let Some(mut cycle_run) = cycle_collector::begin_collection(&held_items) {
            let has_destructors = cycle_run.has_destructors();
            let destructor_items = cycle_run.take_destructor_items();
            if !destructor_items.is_empty() {
                let destructor_start = Instant::now();
                for weak_handle in destructor_items {
                    let Some(object_handle) = weak_handle.upgrade_handle() else {
                        continue;
                    };
                    // A destructor another one triggered already ran.
                    if !object_handle.has_pending_destructor() {
                        continue;
                    }
                    object_handle.mark_destructed();
                    self.nested_resume_entry = resume_entry.cloned();
                    let destructor_result = self.call_destructor(&object_handle);
                    self.nested_resume_entry = None;
                    if let Err(raised_error) = destructor_result {
                        pending_error =
                            Some(self.chain_destructor_error(pending_error, raised_error));
                    }
                    held_items.push(object_handle);
                }
                cycle_collector::add_destructor_time(destructor_start.elapsed().as_nanos());
                // Only an object nothing else references now stays (php-src
                // leaves it in the buffer with no references); the others
                // go as their references do.
                held_items.retain(|held_object| held_object.get_handle_count() == 1);
            }
            total_count += cycle_run.finish_collection();
            if !has_destructors || did_rerun {
                break;
            }
            did_rerun = true;
        }
        drop(held_items);
        (total_count, pending_error)
    }

    /// [`Self::run_cycle_collection`] from a built-in function: the
    /// calling frame goes back on the stack while the destructors run.
    pub(super) fn run_parked_collection(
        &mut self,
        parked_frame: Option<&mut CallFrame>,
        resume_entry: &TraceEntry,
    ) -> (u32, Option<RaisedError>) {
        let Some(parked_frame) = parked_frame else {
            return self.run_cycle_collection(Some(resume_entry));
        };
        let placeholder_frame = self.create_placeholder_frame(parked_frame);
        let saved_frame = std::mem::replace(parked_frame, placeholder_frame);
        self.frame_items.push(Box::new(saved_frame));
        let collection_result = self.run_cycle_collection(Some(resume_entry));
        *parked_frame = *self.frame_items.pop().expect("the parked frame");
        self.active_unit_path = parked_frame.function_handle.unit_path.clone();
        collection_result
    }

    /// Runs the destructors of the objects a built-in function released,
    /// while it runs (see `NativeContext::run_released_destructors`); the
    /// built-in's frame goes back on the stack meanwhile. Every queued
    /// destructor runs; an exception one throws becomes the previous
    /// exception of the next one's.
    pub(super) fn run_parked_destructors(
        &mut self,
        parked_frame: &mut CallFrame,
    ) -> Result<(), RaisedError> {
        let placeholder_frame = self.create_placeholder_frame(parked_frame);
        let saved_frame = std::mem::replace(parked_frame, placeholder_frame);
        self.frame_items.push(Box::new(saved_frame));
        let mut pending_error: Option<RaisedError> = None;
        loop {
            let released_items = nphp_runtime::php_object::take_pending_destructor_items();
            if released_items.is_empty() {
                break;
            }
            for released_object in released_items {
                if let Err(raised_error) = self.call_destructor(&released_object) {
                    pending_error = Some(self.chain_destructor_error(pending_error, raised_error));
                }
                drop(released_object);
            }
        }
        *parked_frame = *self.frame_items.pop().expect("the parked frame");
        self.active_unit_path = parked_frame.call_path.clone();
        match pending_error {
            Some(raised_error) => Err(raised_error),
            None => Ok(()),
        }
    }

    /// The collection that starts when the root buffer filled up (php-src
    /// runs it from `gc_possible_root_when_full()`), then the threshold
    /// adjustment.
    pub(super) fn run_requested_collection(&mut self) -> Option<RunStop> {
        if !cycle_collector::take_collection_request() || !cycle_collector::is_collector_enabled() {
            return None;
        }
        let live_object_count = nphp_runtime::php_object::get_live_object_count();
        let (collected_count, pending_error) = self.run_cycle_collection(None);
        // A destructor that breaks its object's cycle (a generator's or a
        // fiber's closes its frame) lets reference counting free the
        // garbage during the collection, outside the passes' count (which
        // `gc_collect_cycles()` returns as php-src does); php-src keeps such
        // garbage in its buffer and frees it in the rerun. The threshold
        // adjustment gets the objects freed: without them, a collection
        // that freed thousands of generators would count none, and the
        // collections would come ever further apart (memory growing in a
        // long-running script).
        let freed_count =
            live_object_count.saturating_sub(nphp_runtime::php_object::get_live_object_count());
        cycle_collector::adjust_collection_threshold(
            collected_count.max(u32::try_from(freed_count).unwrap_or(u32::MAX)),
        );
        let raised_error = pending_error?;
        self.convert_raised_error(raised_error, true)
    }

    /// A destructor's exception while another one is pending: the new one
    /// gets the old one as its previous exception (php-src's
    /// `zend_objects_destroy_object()`).
    fn chain_destructor_error(
        &mut self,
        old_error: Option<RaisedError>,
        new_error: RaisedError,
    ) -> RaisedError {
        let Some(old_error) = old_error else {
            return new_error;
        };
        if new_error.stop_reason.is_some() {
            return new_error;
        }
        if old_error.stop_reason.is_some() {
            return old_error;
        }
        match (&new_error.thrown_object, old_error.thrown_object) {
            (Some(new_object), Some(old_object)) => {
                self.chain_previous_exception(new_object, old_object);
                new_error
            }
            _ => new_error,
        }
    }
}
