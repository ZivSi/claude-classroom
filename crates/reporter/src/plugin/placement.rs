//! How the page appears inside T3 Code.

use std::path::Path;

/// Puts the page into T3 Code, or takes it out again when there is no `url`. The one place for all that touches T3 Code itself.
///
/// It is called at the end of `plugin install` (also of a repeated one, so it has to cope with what it did before), when the page
/// already answers, and at the start of `plugin uninstall`. `url` has the secret in it. The result are lines for the person.
/// An error is shown, but the rest of the installation stays.
pub fn in_t3_code(_state_dir: &Path, _t3_home: &Path, _url: Option<&str>) -> Result<Vec<String>, String> {
    Ok(Vec::new())
}
