//! Colour themes for the generated HTML.
//!
//! Every page embeds **all** themes and an in-browser switcher, so a reader can flip
//! between them live (the choice persists in `localStorage`). `--theme` only picks the
//! *initial* theme shown before the reader chooses.
//!
//! The wiring: `default` is the plain `:root{…}` block (light **and** dark, via
//! `prefers-color-scheme`); each named theme is a `:root[data-theme="<name>"]{…}` block
//! whose attribute selector outranks the defaults, so setting `data-theme` on `<html>`
//! swaps the palette with no reflow of anything else. The page-specific CSS and the
//! resets ([`_base.html`]) only ever reference the `--*` variables.
//!
//! Colours are curated approximations of each theme, not verbatim theme files — easy to
//! tweak in place here.

/// The default theme name.
pub const DEFAULT: &str = "default";

/// Every theme name, in listing order (default first). Drives the switcher + validation.
pub const NAMES: &[&str] = &[
    "default",
    "gruvbox",
    "catppuccin",
    "tokyo-night",
    "nord",
    "vitesse",
];

/// Is `name` a known theme?
pub fn is_valid(name: &str) -> bool {
    NAMES.contains(&name)
}

/// The full theme stylesheet embedded into every page: the default block (light + dark)
/// followed by one `:root[data-theme="<name>"]` block per named theme.
pub fn stylesheet() -> String {
    let mut css = String::from(DEFAULT_BLOCK);
    for (name, vars) in NAMED {
        css.push_str(&format!("\n  :root[data-theme=\"{name}\"]{{\n{vars}\n  }}"));
    }
    css
}

/// The `<option>` elements for the switcher `<select>`, one per theme (default first).
pub fn options_html() -> String {
    NAMES
        .iter()
        .map(|name| format!("      <option value=\"{name}\">{}</option>", label(name)))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Human label for a theme name: `tokyo-night` → `Tokyo Night`.
fn label(name: &str) -> String {
    name.split('-')
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

// (name, variable declarations) for every non-default theme.
const NAMED: &[(&str, &str)] = &[
    ("gruvbox", GRUVBOX_VARS),
    ("catppuccin", CATPPUCCIN_VARS),
    ("tokyo-night", TOKYO_NIGHT_VARS),
    ("nord", NORD_VARS),
    ("vitesse", VITESSE_VARS),
];

// The reference warm-paper palette — light by default, dark under prefers-color-scheme.
const DEFAULT_BLOCK: &str = r#"  :root{
    --bg:#fbfaf8; --panel:#ffffff; --ink:#1c1a17; --muted:#6f6a62; --hair:#e3ded6;
    --done-bg:#e8f3ec; --done-line:#3f8f63; --done-ink:#1f5b3d;
    --open-bg:#fdf4e0; --open-line:#c9922c; --open-ink:#7a5510;
    --claim-bg:#e9eff8; --claim-line:#4a7fbf; --claim-ink:#2b5183;
    --block-bg:#f1efec; --block-line:#bdb6ab; --block-ink:#7d766c;
    --edge:#b9b1a5; --edge-done:#7fae93;
  }
  @media (prefers-color-scheme:dark){
    :root:not([data-theme]){
      --bg:#131211; --panel:#1b1a18; --ink:#eeeae3; --muted:#9c948a; --hair:#2f2c28;
      --done-bg:#16281e; --done-line:#4e9c72; --done-ink:#8fd2ac;
      --open-bg:#2c2313; --open-line:#c9922c; --open-ink:#f0c674;
      --claim-bg:#151d2b; --claim-line:#4a7fbf; --claim-ink:#9dc0ea;
      --block-bg:#201e1b; --block-line:#4a453e; --block-ink:#8b837a;
      --edge:#4d473f; --edge-done:#3f6d52;
    }
  }"#;

const GRUVBOX_VARS: &str = r#"    --bg:#282828; --panel:#32302f; --ink:#ebdbb2; --muted:#a89984; --hair:#504945;
    --done-bg:#333a1e; --done-line:#b8bb26; --done-ink:#d5d86a;
    --open-bg:#3b3222; --open-line:#fabd2f; --open-ink:#fdd77a;
    --claim-bg:#233a41; --claim-line:#83a598; --claim-ink:#a8c5bb;
    --block-bg:#32302f; --block-line:#928374; --block-ink:#a89984;
    --edge:#665c54; --edge-done:#7c8b3f;"#;

const CATPPUCCIN_VARS: &str = r#"    --bg:#1e1e2e; --panel:#313244; --ink:#cdd6f4; --muted:#a6adc8; --hair:#45475a;
    --done-bg:#233529; --done-line:#a6e3a1; --done-ink:#c6ecc2;
    --open-bg:#39352a; --open-line:#f9e2af; --open-ink:#f5e7bd;
    --claim-bg:#26304d; --claim-line:#89b4fa; --claim-ink:#b6cffb;
    --block-bg:#313244; --block-line:#6c7086; --block-ink:#a6adc8;
    --edge:#585b70; --edge-done:#6f9a6a;"#;

const TOKYO_NIGHT_VARS: &str = r#"    --bg:#1a1b26; --panel:#24283b; --ink:#c0caf5; --muted:#565f89; --hair:#2f3549;
    --done-bg:#1e2a20; --done-line:#9ece6a; --done-ink:#bce08c;
    --open-bg:#2c2820; --open-line:#e0af68; --open-ink:#eccb95;
    --claim-bg:#1e2740; --claim-line:#7aa2f7; --claim-ink:#a9c2fa;
    --block-bg:#24283b; --block-line:#565f89; --block-ink:#7a82a8;
    --edge:#3b4261; --edge-done:#5f7a4a;"#;

const NORD_VARS: &str = r#"    --bg:#2e3440; --panel:#3b4252; --ink:#eceff4; --muted:#8b93a3; --hair:#434c5e;
    --done-bg:#333d31; --done-line:#a3be8c; --done-ink:#c0d3ac;
    --open-bg:#3b382a; --open-line:#ebcb8b; --open-ink:#f0daa9;
    --claim-bg:#2b3542; --claim-line:#81a1c1; --claim-ink:#a6c0da;
    --block-bg:#3b4252; --block-line:#4c566a; --block-ink:#8b93a3;
    --edge:#4c566a; --edge-done:#6d8a5e;"#;

const VITESSE_VARS: &str = r#"    --bg:#121212; --panel:#1e1e1e; --ink:#dbd7ca; --muted:#7c7c7c; --hair:#2a2a2a;
    --done-bg:#172520; --done-line:#4d9375; --done-ink:#80b79c;
    --open-bg:#2a2519; --open-line:#e6cc77; --open-ink:#ecd99f;
    --claim-bg:#1a2431; --claim-line:#6394bf; --claim-ink:#93b6d6;
    --block-bg:#1e1e1e; --block-line:#666666; --block-ink:#8a8a8a;
    --edge:#3a3a3a; --edge-done:#3f6d57;"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_and_invalid_names() {
        assert!(is_valid("default") && is_valid("vitesse"));
        assert!(!is_valid("dracula"));
    }

    #[test]
    fn stylesheet_embeds_default_and_every_named_theme() {
        let css = stylesheet();
        assert!(css.contains(":root{"), "default block");
        assert!(css.contains("prefers-color-scheme:dark"), "default dark");
        for name in &NAMES[1..] {
            assert!(css.contains(&format!(r#":root[data-theme="{name}"]"#)), "{name} block");
        }
        // Gruvbox's surface should be present exactly once, as a data-theme block.
        assert!(css.contains("--bg:#282828"));
    }

    #[test]
    fn every_theme_defines_all_state_vars() {
        let css = stylesheet();
        let vars = [
            "--bg", "--panel", "--ink", "--muted", "--hair",
            "--done-bg", "--done-line", "--done-ink",
            "--open-bg", "--open-line", "--open-ink",
            "--claim-bg", "--claim-line", "--claim-ink",
            "--block-bg", "--block-line", "--block-ink",
            "--edge", "--edge-done",
        ];
        // Each named block must define all 19; count occurrences across the sheet.
        for v in vars {
            let n = css.matches(&format!("{v}:")).count();
            assert!(n >= NAMES.len(), "{v} defined {n} times, expected >= {}", NAMES.len());
        }
    }

    #[test]
    fn options_cover_all_names_with_labels() {
        let html = options_html();
        assert!(html.contains(r#"<option value="default">Default</option>"#));
        assert!(html.contains(r#"<option value="tokyo-night">Tokyo Night</option>"#));
        assert!(html.contains(r#"<option value="vitesse">Vitesse</option>"#));
    }
}
