use crate::categories::Category;
use crate::error::CoreError;
use crate::{normalize, now, search, ComprasCore};
use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

#[derive(uniffi::Record, Debug)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub category_id: Option<String>,
    pub needed: bool,
    pub in_cart: bool,
}

impl Item {
    pub(crate) fn from_row(row: &rusqlite::Row) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get("id")?,
            name: row.get("name")?,
            category_id: row.get("category_id")?,
            needed: row.get("needed")?,
            in_cart: row.get("in_cart")?,
        })
    }
}

#[derive(uniffi::Enum, Debug)]
pub enum CategoryFilter {
    All,
    Category { id: String },
    Other,
}

#[derive(uniffi::Record, Debug)]
pub struct HomeList {
    pub categories: Vec<Category>,
    pub has_others_category: bool, // Whether to show the Other chip (false if all items have categories)
    pub items: Vec<Item>,
}

#[derive(uniffi::Record, Debug)]
pub struct ItemSearchResults {
    pub items: Vec<Item>,
    pub exact_match: bool,
}

#[uniffi::export]
impl ComprasCore {
    pub fn get_home_list(&self, filter: CategoryFilter) -> Result<HomeList, CoreError> {
        let conn = self.db();

        let (condition, category_id) = match &filter {
            CategoryFilter::All => ("", None),
            CategoryFilter::Category { id } => ("AND category_id = ?1", Some(id.as_str())),
            CategoryFilter::Other => ("AND category_id IS NULL", None),
        };

        let mut statement = conn.prepare(&format!(
            "SELECT id, name, category_id, needed, in_cart
            FROM items
            WHERE deleted_at IS NULL
                {condition}
            ORDER BY needed, normalized_name",
        ))?;

        let items = statement
            .query_map(rusqlite::params_from_iter(category_id), Item::from_row)?
            .collect::<Result<Vec<_>, _>>()?;

        let mut statement = conn.prepare(
            "SELECT id, name, color_hex
            FROM categories
            WHERE deleted_at IS NULL
                AND EXISTS (
                    SELECT 1
                    FROM items
                    WHERE items.category_id = categories.id
                        AND items.deleted_at IS NULL
                )
            ORDER BY position",
        )?;

        let categories = statement
            .query_map([], Category::from_row)?
            .collect::<Result<Vec<_>, _>>()?;

        let has_others_category: bool = conn.query_row(
            "SELECT EXISTS (
                SELECT 1
                FROM items
                WHERE deleted_at IS NULL
                    AND category_id IS NULL
            )",
            [],
            |row| row.get(0),
        )?;

        Ok(HomeList {
            categories,
            has_others_category,
            items,
        })
    }

    pub fn search_items(&self, text: String) -> Result<ItemSearchResults, CoreError> {
        let conn = self.db();

        let mut statement = conn.prepare(
            "SELECT id, name, category_id, needed, in_cart, normalized_name
            FROM items
            WHERE deleted_at IS NULL
            ORDER BY normalized_name",
        )?;

        let candidates = statement
            .query_map([], |row| {
                Ok((row.get("normalized_name")?, Item::from_row(row)?))
            })?
            .collect::<Result<Vec<(String, Item)>, _>>()?;

        let found = search::rank(&text, candidates);

        Ok(ItemSearchResults {
            items: found.matches,
            exact_match: found.exact_match,
        })
    }

    /// Fails with `NotFound` if the category is unknown or deleted,
    /// and with `AlreadyExists` if an item that isn't deleted has the same name (normalized)
    pub fn create_item(
        &self,
        name: String,
        category_id: Option<String>,
    ) -> Result<Item, CoreError> {
        let conn = self.db();
        let name = name.trim().to_string();
        let normalized_name = normalize(&name);

        if let Some(category_id) = &category_id {
            if !category_exists(&conn, category_id)? {
                return Err(CoreError::NotFound);
            }
        }

        let taken: bool = conn.query_row(
            "SELECT EXISTS (
                SELECT 1
                FROM items
                WHERE normalized_name = ?1
                    AND deleted_at IS NULL
            )",
            rusqlite::params![normalized_name],
            |row| row.get(0),
        )?;

        if taken {
            return Err(CoreError::AlreadyExists);
        }

        let id = Uuid::new_v4().to_string();

        conn.execute(
            "INSERT INTO items
            (id, name, normalized_name, category_id, needed, in_cart, created_at, updated_at)
            VALUES
            (?1, ?2, ?3, ?4, TRUE, FALSE, ?5, ?5)",
            rusqlite::params![id, name, normalized_name, category_id, now()],
        )?;

        Ok(Item {
            id,
            name,
            category_id,
            needed: true,
            in_cart: false,
        })
    }

    pub fn update_item(
        &self,
        id: String,
        name: String,
        category_id: Option<String>,
    ) -> Result<Item, CoreError> {
        let conn = self.db();
        let name = name.trim().to_string();
        let normalized_name = normalize(&name);

        if let Some(category_id) = &category_id {
            if !category_exists(&conn, category_id)? {
                return Err(CoreError::NotFound);
            }
        }

        let taken: bool = conn.query_row(
            "SELECT EXISTS (
                SELECT 1
                FROM items
                WHERE normalized_name = ?1
                    AND id != ?2
                    AND deleted_at IS NULL
            )",
            rusqlite::params![normalized_name, id],
            |row| row.get(0),
        )?;

        if taken {
            return Err(CoreError::AlreadyExists);
        }

        let item = conn
            .query_row(
                "UPDATE items
            SET name = ?1, normalized_name = ?2, category_id = ?3, updated_at = ?4
            WHERE id = ?5 AND deleted_at IS NULL
            RETURNING id, name, category_id, needed, in_cart",
                rusqlite::params![name, normalized_name, category_id, now(), id],
                Item::from_row,
            )
            .optional()?;

        item.ok_or(CoreError::NotFound)
    }

    pub fn delete_item(&self, id: String) -> Result<(), CoreError> {
        let conn = self.db();

        let changed = conn.execute(
            "UPDATE items
            SET deleted_at = ?1, updated_at = ?1
            WHERE id = ?2 AND deleted_at IS NULL",
            rusqlite::params![now(), id],
        )?;

        if changed == 0 {
            return Err(CoreError::NotFound);
        }

        Ok(())
    }

    pub fn mark_needed(&self, id: String) -> Result<(), CoreError> {
        let conn = self.db();

        let changed = conn.execute(
            "UPDATE items
            SET needed = TRUE, updated_at = ?1
            WHERE id = ?2 AND deleted_at IS NULL",
            rusqlite::params![now(), id],
        )?;

        if changed == 0 {
            return Err(CoreError::NotFound);
        }

        Ok(())
    }

    pub fn mark_not_needed(&self, id: String) -> Result<(), CoreError> {
        let conn = self.db();

        let changed = conn.execute(
            "UPDATE items
            SET needed = FALSE, in_cart = FALSE, updated_at = ?1
            WHERE id = ?2 AND deleted_at IS NULL",
            rusqlite::params![now(), id],
        )?;

        if changed == 0 {
            return Err(CoreError::NotFound);
        }

        Ok(())
    }
}

fn category_exists(conn: &Connection, category_id: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (
            SELECT 1
            FROM categories
            WHERE id = ?1
                AND deleted_at IS NULL
        )",
        rusqlite::params![category_id],
        |row| row.get(0),
    )
}

#[cfg(test)]
mod tests {
    use super::CategoryFilter;
    use crate::error::CoreError;
    use crate::ComprasCore;
    use std::sync::Arc;

    fn new_core() -> Arc<ComprasCore> {
        ComprasCore::init(":memory:".into(), "en".into()).unwrap()
    }

    fn home_names(core: &ComprasCore, filter: CategoryFilter) -> Vec<String> {
        core.get_home_list(filter)
            .unwrap()
            .items
            .into_iter()
            .map(|item| item.name)
            .collect()
    }

    fn search_names(core: &ComprasCore, text: &str) -> Vec<String> {
        core.search_items(text.into())
            .unwrap()
            .items
            .into_iter()
            .map(|item| item.name)
            .collect()
    }

    #[test]
    fn create_returns_the_new_item() {
        let core = new_core();
        let bakery = core.get_categories().unwrap()[1].id.clone();

        let bread = core
            .create_item(" Bread ".into(), Some(bakery.clone()))
            .unwrap();

        assert_eq!(bread.id.len(), 36);
        assert_eq!(bread.name, "Bread", "no spaces around the name");
        assert_eq!(bread.category_id, Some(bakery));
    }

    #[test]
    fn a_new_item_is_on_the_list() {
        let core = new_core();
        let milk = core.create_item("Milk".into(), None).unwrap();

        let needed: bool = core
            .db()
            .query_row(
                "SELECT needed FROM items WHERE id = ?1",
                rusqlite::params![milk.id],
                |row| row.get(0),
            )
            .unwrap();

        assert!(needed);
    }

    #[test]
    fn deleted_and_unknown_categories_are_not_found() {
        let core = new_core();
        let bakery = core.get_categories().unwrap()[1].id.clone();
        core.delete_category(bakery.clone()).unwrap();

        for category_id in [bakery, "nope".to_string()] {
            let create = core.create_item("Bread".into(), Some(category_id));

            assert!(matches!(create, Err(CoreError::NotFound)));
        }
    }

    #[test]
    fn names_are_compared_ignoring_case_accents_and_spaces() {
        let core = new_core();
        core.create_item("Açúcar mascavado".into(), None).unwrap();

        let duplicates = [
            "açúcar mascavado",
            " ACUCAR Mascavado ",
            "Ac\u{327}u\u{301}car mascavado", // accents as separate marks, as pasted text can be
        ];

        for name in duplicates {
            let duplicate = core.create_item(name.into(), None);

            assert!(matches!(duplicate, Err(CoreError::AlreadyExists)), "{name}");
        }
    }

    #[test]
    fn a_deleted_items_name_can_be_used_again() {
        let core = new_core();
        let milk = core.create_item("Milk".into(), None).unwrap();

        core.delete_item(milk.id.clone()).unwrap();

        let new_milk = core.create_item("Milk".into(), None).unwrap();

        assert_ne!(new_milk.id, milk.id);
    }

    #[test]
    fn home_list_shows_items_off_the_list_first_then_alphabetically() {
        let core = new_core();
        let milk = core.create_item("Milk".into(), None).unwrap();
        core.create_item("Bread".into(), None).unwrap();
        let water = core.create_item("Água".into(), None).unwrap();

        core.mark_not_needed(milk.id).unwrap();
        core.mark_not_needed(water.id).unwrap();

        assert_eq!(
            home_names(&core, CategoryFilter::All),
            ["Água", "Milk", "Bread"]
        );
    }

    #[test]
    fn mark_needed_and_mark_not_needed_switch_the_flag() {
        let core = new_core();
        let milk = core.create_item("Milk".into(), None).unwrap();

        core.mark_not_needed(milk.id.clone()).unwrap();
        core.mark_not_needed(milk.id.clone()).unwrap(); // twice is harmless
        let not_needed = core.get_home_list(CategoryFilter::All).unwrap().items[0].needed;

        core.mark_needed(milk.id).unwrap();
        let needed = core.get_home_list(CategoryFilter::All).unwrap().items[0].needed;

        assert!(!not_needed);
        assert!(needed);
    }

    #[test]
    fn unknown_and_deleted_items_are_not_found() {
        let core = new_core();
        let milk = core.create_item("Milk".into(), None).unwrap();

        core.delete_item(milk.id.clone()).unwrap();

        for id in [milk.id, "nope".to_string()] {
            assert!(matches!(
                core.mark_needed(id.clone()),
                Err(CoreError::NotFound)
            ));
            assert!(matches!(
                core.mark_not_needed(id.clone()),
                Err(CoreError::NotFound)
            ));

            let update = core.update_item(id.clone(), "Oat milk".into(), None);
            assert!(matches!(update, Err(CoreError::NotFound)));

            assert!(matches!(core.delete_item(id), Err(CoreError::NotFound)));
        }
    }

    #[test]
    fn the_filter_keeps_one_category_or_other() {
        let core = new_core();
        let bakery = core.get_categories().unwrap()[1].id.clone();
        core.create_item("Bread".into(), Some(bakery.clone()))
            .unwrap();
        core.create_item("Salt".into(), None).unwrap();

        assert_eq!(home_names(&core, CategoryFilter::All), ["Bread", "Salt"]);
        assert_eq!(
            home_names(&core, CategoryFilter::Category { id: bakery }),
            ["Bread"]
        );
        assert_eq!(home_names(&core, CategoryFilter::Other), ["Salt"]);
    }

    #[test]
    fn chips_are_the_categories_with_items_and_other() {
        let core = new_core();
        let categories = core.get_categories().unwrap();
        core.create_item("Milk".into(), Some(categories[3].id.clone()))
            .unwrap(); // Dairy & eggs
        core.create_item("Bread".into(), Some(categories[1].id.clone()))
            .unwrap(); // Bakery

        let home = core.get_home_list(CategoryFilter::All).unwrap();
        let chips: Vec<String> = home
            .categories
            .into_iter()
            .map(|category| category.name)
            .collect();

        assert_eq!(
            chips,
            ["Bakery", "Dairy & eggs"],
            "store order, only those with items"
        );
        assert!(!home.has_others_category);

        core.create_item("Salt".into(), None).unwrap();

        assert!(
            core.get_home_list(CategoryFilter::All)
                .unwrap()
                .has_others_category
        );
    }

    #[test]
    fn deleting_a_category_moves_its_items_to_other() {
        let core = new_core();
        let bakery = core.get_categories().unwrap()[1].id.clone();
        core.create_item("Bread".into(), Some(bakery.clone()))
            .unwrap();

        core.delete_category(bakery).unwrap();
        let home = core.get_home_list(CategoryFilter::Other).unwrap();

        assert!(home.categories.is_empty());
        assert!(home.has_others_category);
        assert_eq!(home.items[0].name, "Bread");
        assert_eq!(home.items[0].category_id, None);
    }

    #[test]
    fn update_changes_the_name_and_category() {
        let core = new_core();
        let bakery = core.get_categories().unwrap()[1].id.clone();
        let milk = core.create_item("Milk".into(), None).unwrap();
        core.mark_not_needed(milk.id.clone()).unwrap();

        let updated = core
            .update_item(milk.id, " Oat milk ".into(), Some(bakery.clone()))
            .unwrap();

        assert_eq!(updated.name, "Oat milk", "no spaces around the name");
        assert_eq!(updated.category_id, Some(bakery));
        assert!(!updated.needed, "editing doesn't put it back on the list");
        assert_eq!(home_names(&core, CategoryFilter::All), ["Oat milk"]);
    }

    #[test]
    fn renaming_to_a_taken_name_fails_but_an_item_keeps_its_own() {
        let core = new_core();
        let milk = core.create_item("Milk".into(), None).unwrap();
        let bread = core.create_item("Bread".into(), None).unwrap();

        let rename = core.update_item(bread.id, "milk".into(), None);
        let recase = core.update_item(milk.id, "MILK".into(), None);

        assert!(matches!(rename, Err(CoreError::AlreadyExists)));
        assert!(recase.is_ok(), "its own name doesn't count");
    }

    #[test]
    fn a_renamed_item_frees_its_old_name() {
        let core = new_core();
        let milk = core.create_item("Milk".into(), None).unwrap();
        core.update_item(milk.id, "Oat milk".into(), None).unwrap();

        let old_name = core.create_item("Milk".into(), None);
        let new_name = core.create_item("oat milk".into(), None);

        assert!(old_name.is_ok(), "the old name is free");
        assert!(
            matches!(new_name, Err(CoreError::AlreadyExists)),
            "the new name is taken"
        );
    }

    #[test]
    fn update_refuses_a_deleted_or_unknown_category() {
        let core = new_core();
        let bakery = core.get_categories().unwrap()[1].id.clone();
        let milk = core.create_item("Milk".into(), None).unwrap();
        core.delete_category(bakery.clone()).unwrap();

        for category_id in [bakery, "nope".to_string()] {
            let update = core.update_item(milk.id.clone(), "Milk".into(), Some(category_id));

            assert!(matches!(update, Err(CoreError::NotFound)));
        }
    }

    #[test]
    fn delete_hides_the_item_but_keeps_the_row() {
        let core = new_core();
        let milk = core.create_item("Milk".into(), None).unwrap();

        core.delete_item(milk.id).unwrap();
        let rows: i64 = core
            .db()
            .query_row("SELECT COUNT(*) FROM items", [], |row| row.get(0))
            .unwrap();

        assert!(core
            .get_home_list(CategoryFilter::All)
            .unwrap()
            .items
            .is_empty());
        assert_eq!(rows, 1, "a soft delete keeps the row");
    }

    #[test]
    fn search_items_orders_each_rank_alphabetically() {
        let core = new_core();
        for name in ["Salami", "Oat milk", "Mince", "Milk"] {
            core.create_item(name.into(), None).unwrap();
        }

        assert_eq!(
            search_names(&core, "mi"),
            ["Milk", "Mince", "Oat milk", "Salami"]
        );
    }

    #[test]
    fn search_items_skips_deleted_items() {
        let core = new_core();
        core.create_item("Milk".into(), None).unwrap();
        let bread = core.create_item("Bread".into(), None).unwrap();
        core.delete_item(bread.id).unwrap();

        let bread_search = core.search_items("bread".into()).unwrap();

        assert!(core.search_items("milk".into()).unwrap().exact_match);
        assert!(bread_search.items.is_empty() && !bread_search.exact_match);
    }

    #[test]
    fn search_items_says_whether_each_item_is_on_the_list() {
        let core = new_core();
        core.create_item("Milk".into(), None).unwrap();
        let cheese = core.create_item("Mild Cheese".into(), None).unwrap();
        core.mark_not_needed(cheese.id).unwrap();

        let results = core.search_items("mil".into()).unwrap();
        let on_the_list: Vec<bool> = results.items.iter().map(|item| item.needed).collect();

        assert_eq!(search_names(&core, "mil"), ["Mild Cheese", "Milk"]);
        assert_eq!(on_the_list, [false, true]);
    }
}
