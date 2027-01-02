use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::Value;

const RECOMMENDATION: &str = "personal-recommendation";
const EDITORIAL_ITEM: &str = "editorial-items";
const NESTED_AT_MOST: usize = 4;
const A_SHELF_IS_A_REPEAT_FROM_SHARED: usize = 2;
const RECENTLY_PLAYED: &str = "recently-played";
const FILLED_IN_KINDS: [&str; 8] = [
    "albums",
    "library-albums",
    "playlists",
    "library-playlists",
    "stations",
    "artists",
    "songs",
    "library-songs",
];

pub type Reference = (String, String);

#[derive(Clone, Debug, PartialEq)]
pub struct Recommended {
    pub title: String,
    pub reason: Option<String>,
    pub items: Vec<Value>,
    pub recently_played: bool,
}

fn said(field: Option<&Value>) -> Option<String> {
    field
        .and_then(|field| field.get("stringForDisplay").or(Some(field)))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn kind_of(item: &Value) -> Option<&str> {
    item.get("type").and_then(Value::as_str)
}

fn contents_of(item: &Value) -> &[Value] {
    item.pointer("/relationships/contents/data")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

fn opened_from_the_editor(item: &Value, depth: usize) -> Option<Value> {
    if depth > NESTED_AT_MOST {
        return None;
    }

    if kind_of(item) != Some(EDITORIAL_ITEM) {
        return Some(item.clone());
    }

    [
        "/relationships/primary-content/data",
        "/relationships/contents/data",
    ]
    .into_iter()
    .filter_map(|pointer| item.pointer(pointer).and_then(Value::as_array))
    .flatten()
    .find_map(|inner| opened_from_the_editor(inner, depth + 1))
}

fn recommended_within(recommendation: &Value, depth: usize, shelves: &mut Vec<Recommended>) {
    if depth > NESTED_AT_MOST || kind_of(recommendation) != Some(RECOMMENDATION) {
        return;
    }

    let attributes = recommendation.get("attributes");
    let nested = recommendation
        .pointer("/relationships/recommendations/data")
        .and_then(Value::as_array);

    if let Some(nested) = nested {
        for inner in nested {
            recommended_within(inner, depth + 1, shelves);
        }
    }

    let Some(title) = said(attributes.and_then(|fields| fields.get("title"))) else {
        return;
    };
    let items: Vec<Value> = contents_of(recommendation)
        .iter()
        .filter_map(|item| opened_from_the_editor(item, 0))
        .collect();

    if items.is_empty() {
        return;
    }

    shelves.push(Recommended {
        title,
        reason: said(attributes.and_then(|fields| fields.get("reason"))),
        items,
        recently_played: attributes
            .and_then(|fields| fields.get("kind"))
            .and_then(Value::as_str)
            == Some(RECENTLY_PLAYED),
    });
}

pub fn recommended_on(pages: &[Value]) -> Vec<Recommended> {
    let mut shelves = Vec::new();

    for item in pages
        .iter()
        .filter_map(|page| page.get("data").and_then(Value::as_array))
        .flatten()
    {
        recommended_within(item, 0, &mut shelves);
    }

    let mut known = HashSet::new();

    shelves.retain(|shelf| known.insert((shelf.title.clone(), ids_of(&shelf.items))));
    shelves
}

pub fn items_on(pages: &[Value]) -> Vec<Value> {
    let mut known = HashSet::new();

    pages
        .iter()
        .filter_map(|page| page.get("data").and_then(Value::as_array))
        .flatten()
        .filter(|item| {
            item.get("id")
                .and_then(Value::as_str)
                .is_some_and(|id| known.insert(id.to_owned()))
        })
        .cloned()
        .collect()
}

fn ids_of(items: &[Value]) -> Vec<String> {
    items
        .iter()
        .filter_map(|item| item.get("id").and_then(Value::as_str))
        .map(str::to_owned)
        .collect()
}

pub fn is_already_shown(items: &[Value], shown: &[Recommended]) -> bool {
    let ids: HashSet<String> = ids_of(items).into_iter().collect();

    if ids.is_empty() {
        return true;
    }

    shown.iter().any(|shelf| {
        let shared = ids_of(&shelf.items)
            .into_iter()
            .filter(|id| ids.contains(id))
            .count();

        shared * A_SHELF_IS_A_REPEAT_FROM_SHARED >= ids.len()
    })
}

fn reference_of(item: &Value) -> Option<Reference> {
    let kind = kind_of(item)?;
    let id = item.get("id").and_then(Value::as_str)?;

    FILLED_IN_KINDS
        .contains(&kind)
        .then(|| (kind.to_owned(), id.to_owned()))
}

pub fn is_nameless(item: &Value) -> bool {
    item.pointer("/attributes/name")
        .and_then(Value::as_str)
        .is_none_or(|name| name.trim().is_empty())
}

pub fn nameless_by_kind<'a>(
    lists: impl IntoIterator<Item = &'a [Value]>,
) -> BTreeMap<String, Vec<String>> {
    let mut known = HashSet::new();
    let mut by_kind: BTreeMap<String, Vec<String>> = BTreeMap::new();

    for (kind, id) in lists
        .into_iter()
        .flatten()
        .filter(|item| is_nameless(item))
        .filter_map(reference_of)
    {
        if known.insert((kind.clone(), id.clone())) {
            by_kind.entry(kind).or_default().push(id);
        }
    }
    by_kind
}

pub fn found_by_reference(found: Vec<Value>) -> HashMap<Reference, Value> {
    found
        .into_iter()
        .filter(|item| !is_nameless(item))
        .filter_map(|item| Some((reference_of(&item)?, item)))
        .collect()
}

pub fn filled_in(items: &mut [Value], found: &HashMap<Reference, Value>) {
    for item in items.iter_mut().filter(|item| is_nameless(item)) {
        if let Some(whole) = reference_of(item).and_then(|reference| found.get(&reference)) {
            *item = whole.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn album(id: &str) -> Value {
        json!({ "id": id, "type": "albums", "attributes": { "name": id } })
    }

    fn listen_now() -> Value {
        json!({
            "data": [
                {
                    "id": "6-27s5hU6azhJY",
                    "type": "personal-recommendation",
                    "attributes": {
                        "title": { "stringForDisplay": "Made for You" },
                        "reason": { "stringForDisplay": "Updated every week" },
                    },
                    "relationships": {
                        "contents": { "data": [
                            { "id": "pl.pm-1", "type": "playlists", "attributes": { "name": "Favourites Mix" } },
                            { "id": "pl.pm-2", "type": "playlists", "attributes": { "name": "New Music Mix" } },
                        ] }
                    }
                },
                {
                    "id": "group",
                    "type": "personal-recommendation",
                    "attributes": { "isGroupRecommendation": true },
                    "relationships": {
                        "recommendations": { "data": [
                            {
                                "id": "inner",
                                "type": "personal-recommendation",
                                "attributes": {
                        "title": { "stringForDisplay": "Recently Played" },
                        "kind": "recently-played",
                    },
                                "relationships": { "contents": { "data": [album("1"), album("2")] } }
                            }
                        ] }
                    }
                },
                {
                    "id": "editorial",
                    "type": "personal-recommendation",
                    "attributes": { "title": { "stringForDisplay": "Top Picks" } },
                    "relationships": { "contents": { "data": [
                        {
                            "id": "card",
                            "type": "editorial-items",
                            "relationships": { "contents": { "data": [album("3")] } }
                        }
                    ] } }
                },
                {
                    "id": "empty",
                    "type": "personal-recommendation",
                    "attributes": { "title": { "stringForDisplay": "Nothing here" } },
                    "relationships": { "contents": { "data": [] } }
                },
                {
                    "id": "untitled",
                    "type": "personal-recommendation",
                    "relationships": { "contents": { "data": [album("4")] } }
                }
            ]
        })
    }

    #[test]
    fn each_titled_recommendation_is_a_shelf_a_group_gives_its_own_and_an_editors_card_is_what_it_opens()
     {
        let shelves = recommended_on(&[listen_now()]);
        let titles: Vec<&str> = shelves.iter().map(|shelf| shelf.title.as_str()).collect();

        assert_eq!(titles, ["Made for You", "Recently Played", "Top Picks"]);
        assert_eq!(shelves[0].reason.as_deref(), Some("Updated every week"));
        assert_eq!(shelves[0].items.len(), 2);
        assert_eq!(shelves[2].items[0]["id"], "3");
        assert!(!shelves[0].recently_played);
        assert!(shelves[1].recently_played);
    }

    #[test]
    fn a_page_read_twice_gives_each_shelf_once() {
        let page = listen_now();

        assert_eq!(recommended_on(&[page.clone(), page]).len(), 3);
    }

    #[test]
    fn a_list_mostly_on_a_shelf_already_is_not_shown_again_and_one_mostly_new_is() {
        let shelves = recommended_on(&[listen_now()]);

        assert!(is_already_shown(
            &[album("1"), album("2"), album("9")],
            &shelves
        ));
        assert!(!is_already_shown(
            &[album("7"), album("8"), album("9"), album("1")],
            &shelves
        ));
        assert!(is_already_shown(&[], &shelves));
    }

    #[test]
    fn items_listed_on_several_pages_are_taken_once_in_order() {
        let first = json!({ "data": [album("1"), album("2")] });
        let second = json!({ "data": [album("2"), album("3")] });

        assert_eq!(
            ids_of(&items_on(&[first, second])),
            ["1".to_owned(), "2".to_owned(), "3".to_owned()]
        );
    }

    #[test]
    fn a_bare_reference_is_asked_once_by_kind_and_filled_in_with_what_was_found() {
        let bare = json!({ "id": "l.x45", "type": "library-albums" });
        let named = album("1");

        let mut shelf = vec![
            bare.clone(),
            named.clone(),
            json!({ "id": "v1", "type": "music-videos" }),
        ];
        let history = vec![bare.clone()];

        let asked = nameless_by_kind([shelf.as_slice(), history.as_slice()]);

        assert_eq!(asked.len(), 1);
        assert_eq!(asked["library-albums"], vec!["l.x45".to_owned()]);

        let found = found_by_reference(vec![
            json!({ "id": "l.x45", "type": "library-albums", "attributes": { "name": "Kept", "artistName": "Someone" } }),
            json!({ "id": "l.other", "type": "library-albums", "attributes": {} }),
        ]);

        filled_in(&mut shelf, &found);

        assert_eq!(found.len(), 1);
        assert_eq!(shelf[0]["attributes"]["name"], "Kept");
        assert_eq!(shelf[1], named);
        assert!(is_nameless(&shelf[2]));
    }
}
