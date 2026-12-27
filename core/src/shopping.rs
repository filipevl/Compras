use crate::error::CoreError;
use crate::{now, ComprasCore};

#[uniffi::export]
impl ComprasCore {
    /// Puts the item in the cart. Fails with `NotFound` if the item isn't on the list
    /// (unknown, deleted or not needed).
    pub fn tick(&self, id: String) -> Result<(), CoreError> {
        let conn = self.db();

        let changed = conn.execute(
            "UPDATE items
            SET in_cart = TRUE, updated_at = ?1
            WHERE id = ?2 AND needed = TRUE AND deleted_at IS NULL",
            rusqlite::params![now(), id],
        )?;

        if changed == 0 {
            return Err(CoreError::NotFound);
        }

        Ok(())
    }

    /// Takes this item out of the cart. It stays on the list. Fails with `NotFound` if the item
    /// isn't on the list (unknown, deleted or not needed).
    pub fn untick(&self, id: String) -> Result<(), CoreError> {
        let conn = self.db();

        let changed = conn.execute(
            "UPDATE items
            SET in_cart = FALSE, updated_at = ?1
            WHERE id = ?2 AND needed = TRUE AND deleted_at IS NULL",
            rusqlite::params![now(), id],
        )?;

        if changed == 0 {
            return Err(CoreError::NotFound);
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::error::CoreError;
    use crate::ComprasCore;
    use std::sync::Arc;

    fn new_core() -> Arc<ComprasCore> {
        ComprasCore::init(":memory:".into(), "en".into()).unwrap()
    }

    fn in_cart(core: &ComprasCore, id: &str) -> bool {
        core.db()
            .query_row(
                "SELECT in_cart FROM items WHERE id = ?1",
                rusqlite::params![id],
                |row| row.get(0),
            )
            .unwrap()
    }

    #[test]
    fn tick_and_untick_put_an_item_in_and_out_of_the_cart() {
        let core = new_core();
        let milk = core.create_item("Milk".into(), None).unwrap();

        core.tick(milk.id.clone()).unwrap();
        core.tick(milk.id.clone()).unwrap(); // twice is harmless
        let ticked = in_cart(&core, &milk.id);

        core.untick(milk.id.clone()).unwrap();

        assert!(ticked);
        assert!(!in_cart(&core, &milk.id));
    }

    #[test]
    fn only_items_on_the_list_can_be_ticked() {
        let core = new_core();
        let milk = core.create_item("Milk".into(), None).unwrap();
        let bread = core.create_item("Bread".into(), None).unwrap();
        core.mark_not_needed(milk.id.clone()).unwrap();
        core.delete_item(bread.id.clone()).unwrap();

        for id in [milk.id, bread.id, "nope".to_string()] {
            assert!(
                matches!(core.tick(id.clone()), Err(CoreError::NotFound)),
                "{id}"
            );
            assert!(
                matches!(core.untick(id.clone()), Err(CoreError::NotFound)),
                "{id}"
            );
        }
    }

    #[test]
    fn leaving_the_list_takes_an_item_out_of_the_cart() {
        let core = new_core();
        let milk = core.create_item("Milk".into(), None).unwrap();
        core.tick(milk.id.clone()).unwrap();

        core.mark_not_needed(milk.id.clone()).unwrap();
        core.mark_needed(milk.id.clone()).unwrap();

        assert!(
            !in_cart(&core, &milk.id),
            "back on the list, but not in the cart"
        );
    }
}
