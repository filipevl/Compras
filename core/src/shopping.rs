use crate::categories::Category;
use crate::error::CoreError;
use crate::items::Item;
use crate::{now, ComprasCore};

#[derive(uniffi::Record, Debug)]
pub struct BuyingGroup {
    pub category: Option<Category>, // Optional because of "Other"
    pub items: Vec<Item>,
    pub remaining: u32,
}

#[derive(uniffi::Record, Debug)]
pub struct BuyingList {
    pub groups: Vec<BuyingGroup>,
    pub remaining: u32,
    pub total: u32,
}

#[uniffi::export]
impl ComprasCore {
    pub fn get_buying_list(&self) -> Result<BuyingList, CoreError> {
        let conn = self.db();

        let mut statement = conn.prepare(
            "SELECT
                items.id AS id,
                items.name AS name,
                items.category_id AS category_id,
                items.needed AS needed,
                items.in_cart AS in_cart,
                categories.name AS category_name,
                categories.color_hex AS color_hex
            FROM items
            LEFT JOIN categories ON categories.id = items.category_id
            WHERE items.needed = TRUE AND items.deleted_at IS NULL
            ORDER BY categories.position NULLS LAST, items.normalized_name",
        )?;

        let rows = statement
            .query_map([], |row| {
                let category = match row.get::<_, Option<String>>("category_id")? {
                    Some(id) => Some(Category {
                        id,
                        name: row.get("category_name")?,
                        color_hex: row.get("color_hex")?,
                    }),
                    None => None,
                };

                Ok((category, Item::from_row(row)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut groups: Vec<BuyingGroup> = Vec::new();

        for (category, item) in rows {
            let same_category = groups
                .last()
                .is_some_and(|group| group.category == category);

            if !same_category {
                groups.push(BuyingGroup {
                    category,
                    items: Vec::new(),
                    remaining: 0,
                });
            }

            if let Some(group) = groups.last_mut() {
                if !item.in_cart {
                    group.remaining += 1;
                }
                group.items.push(item);
            }
        }

        let total = groups.iter().map(|group| group.items.len() as u32).sum();
        let remaining = groups.iter().map(|group| group.remaining).sum();

        Ok(BuyingList {
            groups,
            remaining,
            total,
        })
    }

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

    #[test]
    fn buying_list_groups_the_list_in_store_order_with_other_last() {
        let core = new_core();
        let categories = core.get_categories().unwrap();
        let (bakery, dairy) = (categories[1].id.clone(), categories[3].id.clone());
        core.create_item("Milk".into(), Some(dairy.clone()))
            .unwrap();
        core.create_item("Eggs".into(), Some(dairy)).unwrap();
        core.create_item("Salt".into(), None).unwrap();
        core.create_item("Bread".into(), Some(bakery)).unwrap();
        let coffee = core.create_item("Coffee".into(), None).unwrap();
        core.mark_not_needed(coffee.id).unwrap();

        let list = core.get_buying_list().unwrap();
        let groups: Vec<(Option<&str>, Vec<&str>)> = list
            .groups
            .iter()
            .map(|group| {
                let category = group
                    .category
                    .as_ref()
                    .map(|category| category.name.as_str());
                let items: Vec<&str> = group.items.iter().map(|item| item.name.as_str()).collect();
                (category, items)
            })
            .collect();

        assert_eq!(
            groups,
            [
                (Some("Bakery"), vec!["Bread"]),
                (Some("Dairy & eggs"), vec!["Eggs", "Milk"]),
                (None, vec!["Salt"]),
            ],
            "Coffee isn't on the list"
        );
    }

    #[test]
    fn buying_list_counts_what_is_left() {
        let core = new_core();
        let categories = core.get_categories().unwrap();
        let (bakery, dairy) = (categories[1].id.clone(), categories[3].id.clone());
        let milk = core
            .create_item("Milk".into(), Some(dairy.clone()))
            .unwrap();
        core.create_item("Eggs".into(), Some(dairy)).unwrap();
        let bread = core.create_item("Bread".into(), Some(bakery)).unwrap();
        core.tick(milk.id).unwrap();
        core.tick(bread.id).unwrap();

        let list = core.get_buying_list().unwrap();
        let remaining_per_group: Vec<u32> =
            list.groups.iter().map(|group| group.remaining).collect();

        assert_eq!(
            remaining_per_group,
            [0, 1],
            "Bakery is done; Eggs is left in Dairy & eggs"
        );
        assert_eq!((list.remaining, list.total), (1, 3), "1 of 3 remaining");
        assert!(list.groups[1].items[1].in_cart, "Milk is ticked");
    }
}
