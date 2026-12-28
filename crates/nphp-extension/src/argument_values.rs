//! The values a function is given, as it sees them: borrowed, never
//! copied.

use core::marker::PhantomData;

use crate::engine_side;

/// A value a call gives, or one in an array.
#[derive(Clone, Copy)]
pub enum ArgumentValue<'value> {
    /// `null`.
    NullValue,
    /// `true` or `false`.
    BooleanValue(bool),
    /// A whole number.
    IntegerNumber(i64),
    /// A float.
    FloatNumber(f64),
    /// The bytes of a string.
    TextBytes(&'value [u8]),
    /// An array.
    ArrayItems(ArrayReader<'value>),
    /// A closure: what a parameter of type `callable` is given is
    /// called by its number, so this says no more of it.
    ClosureItem,
}

/// A key of an array.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ArrayKey<'key> {
    /// A whole number.
    WholeNumber(i64),
    /// A string. One that writes a whole number (`"12"`) is that number,
    /// as everywhere in PHP.
    TextBytes(&'key [u8]),
}

/// An array to read.
#[derive(Clone, Copy)]
pub struct ArrayReader<'array> {
    /// nphp's own address of it, 0 for an empty one.
    block_address: u64,
    array_life: PhantomData<&'array ()>,
}

impl<'array> ArrayReader<'array> {
    /// The array nphp knows by this address; 0 for an empty one.
    ///
    /// # Safety
    /// It is one of nphp's, alive and unchanged for `'array`.
    #[doc(hidden)]
    #[inline(always)]
    pub const unsafe fn from_address(block_address: u64) -> ArrayReader<'array> {
        ArrayReader {
            block_address,
            array_life: PhantomData,
        }
    }

    /// How many elements it has.
    #[inline]
    pub fn count_items(self) -> usize {
        if self.block_address == 0 {
            return 0;
        }
        // Safety: the reader's address is a live array's.
        unsafe { engine_side::nphp_host_count_items(self.block_address) }
    }

    /// Whether its keys are 0, 1, 2 ... in order (`array_is_list`).
    #[inline]
    pub fn is_list(self) -> bool {
        // Safety: as above.
        self.block_address == 0 || unsafe { engine_side::nphp_host_check_list(self.block_address) }
    }

    /// The value of a key.
    #[inline]
    pub fn find_item(self, array_key: ArrayKey<'_>) -> Option<ArgumentValue<'array>> {
        if self.block_address == 0 {
            return None;
        }
        // Safety: as above; what it gives lives as long as the array.
        unsafe { engine_side::nphp_host_find_item(self.block_address, array_key) }
    }

    /// Its keys and values, in order.
    #[inline]
    pub fn walk_items(self) -> ArrayWalk<'array> {
        ArrayWalk {
            array_reader: self,
            next_place: 0,
        }
    }
}

/// The keys and values of an array, in order
/// ([`ArrayReader::walk_items`]).
#[derive(Clone)]
pub struct ArrayWalk<'array> {
    array_reader: ArrayReader<'array>,
    next_place: usize,
}

impl<'array> Iterator for ArrayWalk<'array> {
    type Item = (ArrayKey<'array>, ArgumentValue<'array>);

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if self.array_reader.block_address == 0 {
            return None;
        }
        // Safety: the reader's address is a live array's, and what it
        // gives lives as long.
        let (place_index, array_key, item_value) = unsafe {
            engine_side::nphp_host_read_place(self.array_reader.block_address, self.next_place)
        }?;
        self.next_place = place_index + 1;
        Some((array_key, item_value))
    }
}
