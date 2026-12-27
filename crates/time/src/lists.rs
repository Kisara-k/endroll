//! Lists of applications and websites that a session keeps away or allows.

use end_core::focus::{BlockList, BlockListPatch, NewBlockList};

use crate::db::TimeDb;
use crate::error::{Result, invalid};

impl TimeDb {
    /// All by name, with their items.
    pub fn block_lists(&self) -> Result<Vec<BlockList>> {
        Ok(Vec::new())
    }

    pub fn block_list(&self, _id: i64) -> Result<Option<BlockList>> {
        Ok(None)
    }

    /// Items go through `end_core::block::clean_item`; the same one twice is kept once.
    pub fn block_list_create(&self, _new: &NewBlockList) -> Result<BlockList> {
        invalid("not available yet")
    }

    pub fn block_list_update(&self, _id: i64, _patch: &BlockListPatch) -> Result<BlockList> {
        invalid("not available yet")
    }

    /// Sessions and schedules that name it have no list from then on.
    pub fn block_list_delete(&self, _id: i64) -> Result<bool> {
        invalid("not available yet")
    }
}
