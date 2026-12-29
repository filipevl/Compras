use crate::normalize;

pub(crate) struct Ranked<T> {
    pub matches: Vec<T>,
    pub exact_match: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Rank {
    SameName,
    StartsWith,
    WordStartsWith,
    Contains,
}

pub(crate) fn rank<T>(text: &str, candidates: Vec<(String, T)>) -> Ranked<T> {
    let query = normalize(text);

    if query.is_empty() {
        return Ranked {
            matches: Vec::new(),
            exact_match: false,
        };
    }

    let mut matches: Vec<(Rank, T)> = candidates
        .into_iter()
        .filter_map(|(name, candidate)| rank_of(&name, &query).map(|rank| (rank, candidate)))
        .collect();

    // Sorts by Rank and also keeps the order they came in within each rank.
    matches.sort_by_key(|(rank, _)| *rank);

    let exact_match = matches
        .first()
        .is_some_and(|(rank, _)| *rank == Rank::SameName);

    Ranked {
        matches: matches
            .into_iter()
            .map(|(_, candidate)| candidate)
            .collect(),
        exact_match,
    }
}

fn rank_of(name: &str, query: &str) -> Option<Rank> {
    if name == query {
        Some(Rank::SameName)
    } else if name.starts_with(query) {
        Some(Rank::StartsWith)
    } else if name.contains(&format!(" {query}")) {
        Some(Rank::WordStartsWith)
    } else if name.contains(query) {
        Some(Rank::Contains)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::rank;
    use crate::normalize;

    fn ranked<'a>(text: &str, names: &[&'a str]) -> Vec<&'a str> {
        let candidates = names.iter().map(|name| (normalize(name), *name)).collect();
        rank(text, candidates).matches
    }

    #[test]
    fn matches_go_from_the_same_name_to_anywhere_in_the_name() {
        let names = ["Buttermilk", "Oat milk", "Bread", "Milkshake", "Milk"];

        assert_eq!(ranked("milk", &names), ["Milk", "Milkshake", "Oat milk", "Buttermilk"]);
    }

    #[test]
    fn ties_keep_the_order_they_came_in() {
        let names = ["Mince", "Salami", "Milk"];

        assert_eq!(ranked("mi", &names), ["Mince", "Milk", "Salami"]);
    }

    #[test]
    fn matching_ignores_case_accents_and_spaces() {
        let names = ["Açúcar mascavado"];

        for text in ["ACUCAR", "   açúcar    mas", "mascavado"] {
            assert_eq!(ranked(&text, &names), ["Açúcar mascavado"], "{text}");
        }
    }

    #[test]
    fn exact_match_is_only_for_the_same_name() {
        let same = rank(" MILK ", vec![(normalize("Milk"), "Milk")]);
        let partial = rank("mil", vec![(normalize("Milk"), "Milk")]);

        assert!(same.exact_match);
        assert!(!partial.exact_match);
    }

    #[test]
    fn empty_text_matches_nothing() {
        let found = rank("    ", vec![(normalize("Milk"), "Milk")]);

        assert!(found.matches.is_empty() && !found.exact_match);
    }
}
