//! An element's static attributes as `h`'s object (tree.js).

use crate::code::Scope;

/// The attributes nearly every element has, by the short names `h` takes for
/// them (tree.js `SHORT`), in the same place among its attributes.
const SHORT: &[(&str, &str)] = &[("F", "data-exact-f"), ("T", "data-exact-text")];

/// `attrs` as a JavaScript object, `0` for none. Inside a mount, `site` is
/// `data-site`'s expression (the caller's site plus the node's offset).
pub(super) fn attrs_object(
    attrs: &[(String, String)],
    site: Option<&str>,
    scope: &Scope,
) -> String {
    if attrs.is_empty() {
        return "0".to_string();
    }
    let fields: Vec<String> = attrs
        .iter()
        .map(|(k, v)| {
            let value = match site {
                Some(site) if k == "data-site" => site.to_string(),
                // tree.js writes a number's text, the attribute's.
                _ if k == "data-exact-f" && v.parse::<u32>().is_ok_and(|n| n.to_string() == *v) => {
                    scope.operand(v.clone())
                }
                _ => scope.operand(serde_json::to_string(v).unwrap()),
            };
            match SHORT.iter().find(|(_, long)| long == k) {
                Some((short, _)) => format!("{short}:{value}"),
                None => format!("{}:{value}", serde_json::to_string(k).unwrap()),
            }
        })
        .collect();
    format!("{{{}}}", fields.join(","))
}
