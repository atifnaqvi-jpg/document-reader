//! A-11b: the note-prompt and note-editor textareas must be legible.
//!
//! Reported against the fix build: typing in the note prompt put the text flush against the
//! top border with the first line half-clipped. The writer was already correct — the three
//! pixel tests in `free_text_appearance.rs` prove the saved file renders its text inside the
//! box — so this is editor chrome, a stylesheet defect, and the stylesheet is what is guarded
//! here.
//!
//! The cause, measured in Chromium rather than guessed: `.page-stage` sets `line-height: 0`
//! so it can shrink-wrap the page raster, and the textareas said `font: inherit`. That is a
//! *shorthand*, so it re-applies the inherited line-height along with the family and size. The
//! textarea's line boxes came out zero pixels tall, every line drew at the same y overprinting
//! itself, and the first line hung above the content box where the border clipped it. A named
//! `line-height` is what overrides the shorthand; `padding` supplies the inset the control never
//! had. `docs/evidence/note-prompt-before-after.png` is the rendered before/after.
//!
//! These guards read the declarations out of `App.css` rather than a computed style, because
//! the measurement that matters is a browser's and the gate does not run one. They are the
//! declarations that regressed, which is the part a future edit would take away.

use std::collections::BTreeSet;
use std::path::PathBuf;

fn app_css() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("src-tauri must have a parent directory")
        .join("src/App.css");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

/// The selector list and body of the first rule whose selector text contains `needle`.
///
/// Deliberately not a regex: the bodies here are flat, and a substring scan cannot be fooled
/// by catastrophic backtracking. Returns `(selectors, declarations)` with the body split into
/// `prop: value` pairs on `;`.
fn rule_containing(css: &str, needle: &str) -> (String, Vec<(String, String)>) {
    for block in css.split('}') {
        let Some((selectors, body)) = block.split_once('{') else {
            continue;
        };
        if !selectors.contains(needle) {
            continue;
        }
        // Trailing comment lines precede the selector; take the last non-empty, non-comment
        // line as the selector text.
        let selector_text = selectors
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with("/*") && !line.starts_with('*'))
            .next_back()
            .unwrap_or_default()
            .to_string();
        let declarations = body
            .split(';')
            .filter_map(|decl| {
                let (prop, value) = decl.split_once(':')?;
                Some((prop.trim().to_string(), value.trim().to_string()))
            })
            .collect();
        return (selector_text, declarations);
    }
    panic!("no rule in App.css mentions `{needle}`");
}

fn declaration<'a>(decls: &'a [(String, String)], prop: &str) -> Option<&'a str> {
    decls
        .iter()
        .find(|(name, _)| name == prop)
        .map(|(_, value)| value.as_str())
}

const TEXTAREA: &str = ".annotation-note-prompt textarea";

#[test]
fn the_textarea_rule_covers_the_note_editor_too() {
    // Both prompts are the same element in two places. A rule narrowed to one of them leaves
    // the other clipped, which is exactly how this defect would return.
    let (selectors, _) = rule_containing(&app_css(), TEXTAREA);
    assert!(
        selectors.contains(".annotation-note-editor textarea"),
        "the textarea rule must cover both prompts; selector was `{selectors}`"
    );
}

#[test]
fn the_textarea_sets_a_line_height_that_overrides_the_inherited_zero() {
    let css = app_css();
    let (_, decls) = rule_containing(&css, TEXTAREA);

    // Absent is the defect: `font: inherit` then re-applies `.page-stage`'s `line-height: 0`,
    // and the lines overprint. `normal` is equally unsound here — it would defer to the same
    // inherited value rather than override it.
    let Some(line_height) = declaration(&decls, "line-height") else {
        panic!(
            "the textarea rule must name a line-height; without one `font: inherit` re-applies \
             .page-stage's `line-height: 0` and every line draws at the same y. Declarations: \
             {decls:?}"
        );
    };
    assert_ne!(
        line_height, "normal",
        "`line-height: normal` does not override the inherited zero; name a length or a ratio"
    );

    // The value must be at least the font size or the same overlap returns in a milder form.
    if let Some(px) = line_height.strip_suffix("px") {
        let px: f64 = px.parse().expect("line-height px must be numeric");
        // This rule sets no font-size, so it inherits the app's ~14px default.
        assert!(
            px >= 14.0,
            "line-height {line_height} is shorter than a 14px line; the text would still overlap"
        );
    } else {
        let ratio: f64 = line_height
            .parse()
            .unwrap_or_else(|_| panic!("line-height `{line_height}` is neither px nor unitless"));
        assert!(
            ratio >= 1.0,
            "line-height ratio {ratio} is shorter than the font; the text would still overlap"
        );
    }
}

#[test]
fn the_textarea_carries_a_top_inset() {
    let css = app_css();
    let (_, decls) = rule_containing(&css, TEXTAREA);
    let Some(padding) = declaration(&decls, "padding") else {
        panic!("the textarea rule must carry a padding inset; declarations: {decls:?}");
    };
    let top: f64 = padding
        .split_whitespace()
        .next()
        .and_then(|value| value.strip_suffix("px"))
        .and_then(|value| value.parse().ok())
        .unwrap_or_else(|| panic!("expected a px top inset in `padding: {padding}`"));

    // Editor chrome, not PDF space: a fixed few pixels. Above zero so the first line cannot
    // touch the border, and small enough that it cannot be mistaken for the writer's own inset
    // scaled by zoom.
    assert!(
        (2.0..=8.0).contains(&top),
        "top inset {top}px is outside the 2-8px range editor chrome should use"
    );
}

#[test]
fn the_free_text_preview_keeps_its_metrics_out_of_the_stylesheet() {
    // A-11 moved font size, leading and inset onto the mark inline, from the writer's
    // constants. Re-adding any of them to the stylesheet would let the preview disagree with
    // the file at every zoom but 1 — the bug A-11 was raised for.
    let css = app_css();
    let (_, decls) = rule_containing(&css, ".kind-free-text");
    for prop in ["font-size", "line-height", "padding"] {
        assert!(
            declaration(&decls, prop).is_none(),
            "`.kind-free-text` must not set `{prop}`: those come from the writer's constants \
             inline, or the preview stops matching the saved file at zoom != 1"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// The signature badge (P3.2 SCOPE-C, D-SG7)
// ---------------------------------------------------------------------------------------------

fn frontend_file(relative: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("src-tauri must have a parent directory")
        .join(relative);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

/// A file's text with its `import` lines removed.
///
/// A mount check asks "is this component *rendered*", and an import line naming it is the opposite
/// answer dressed as the same text. Every call site strips imports first so a file that imports
/// `<SignAction` and never renders it fails, rather than passing on the import.
fn without_import_lines(source: &str) -> String {
    source
        .lines()
        .filter(|line| !line.trim_start().starts_with("import "))
        .collect::<Vec<_>>()
        .join("\n")
}

/// D-SG7 requires the four states to be the *rendered* badge, not merely a computed enum. A
/// component that exists, is tested, and is never mounted satisfies nothing -- and that is not a
/// hypothetical failure mode here: `sign_save` was fully built, fully tested, and unreachable from
/// any UI for a whole unit because no test asked whether anything invoked it. This asks.
#[test]
fn the_signature_badge_is_mounted_in_the_app_not_only_imported() {
    let app = frontend_file("src/App.tsx");
    let without_imports: String = app
        .lines()
        .filter(|line| !line.trim_start().starts_with("import "))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        without_imports.contains("<SignatureBadgeChip"),
        "App.tsx imports the badge but never renders it, so no user can see a signature state"
    );
}

// ---------------------------------------------------------------------------------------------
// The render-error boundary (D10)
// ---------------------------------------------------------------------------------------------

/// The diagnostic boundary is mounted, and mounted in the one position where it can work.
///
/// Same defect as `the_signature_badge_is_mounted_in_the_app_not_only_imported`: a component
/// that exists, is tested, and is never mounted satisfies nothing. For a boundary the position
/// matters as much as the presence — a boundary *inside* `App` cannot catch a throw from `App`
/// itself, so it would look wired up, pass a "does the file mention it" check, and still leave
/// the white window in place.
///
/// The tree lives in `src/root.tsx` rather than `main.tsx` so a test can render it; `main.tsx`
/// creates a React root as a side effect and cannot be imported.
#[test]
fn the_error_boundary_wraps_the_app_rather_than_sitting_inside_it() {
    let main = frontend_file("src/main.tsx");
    let main_body: String = main
        .lines()
        .filter(|line| !line.trim_start().starts_with("import "))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        main_body.contains("<Root />"),
        "main.tsx must mount `Root`, which is the tree carrying the boundary; mounting `App` \
         directly leaves the app unguarded and the entry point unread by every test"
    );

    let root = frontend_file("src/root.tsx");
    let root_body: String = root
        .lines()
        .filter(|line| {
            !line.trim_start().starts_with("import ") && !line.trim_start().starts_with("//")
        })
        .collect::<Vec<_>>()
        .join("\n");
    let boundary = root_body.find("<ErrorBoundary>").unwrap_or_else(|| {
        panic!("root.tsx imports the boundary but never renders it, so a throw still blanks the window")
    });
    let app = root_body
        .find("<App />")
        .expect("root.tsx must render `App`; a root without it is not the app");
    assert!(
        boundary < app,
        "`<ErrorBoundary>` must open before `<App />`: a boundary nested inside `App`, or placed \
         after it, cannot catch the render throw that unmounts the root"
    );
}

/// `unknown` is the honest answer offline, so it must not be styled as a fault. The quiet style is
/// `.sig-badge--neutral`, and only `.sig-badge--valid` may be green.
#[test]
fn only_the_valid_badge_is_green() {
    let css = app_css();
    // `rule_containing` returns a default empty rule when nothing matches, so the selectors are
    // checked too: without that, a deleted `.sig-badge--valid` rule would satisfy every assertion
    // below by having nothing to fail on.
    let (valid_selectors, valid) = rule_containing(&css, ".sig-badge--valid");
    assert!(
        valid_selectors.contains(".sig-badge--valid"),
        "the green badge rule is missing from App.css; `valid` would render unstyled"
    );
    assert!(
        valid
            .iter()
            .any(|(prop, _)| prop == "background" || prop == "color"),
        "the valid badge must be visually distinct or the state is invisible"
    );
    let (neutral_selectors, neutral) = rule_containing(&css, ".sig-badge--neutral");
    assert!(
        neutral_selectors.contains(".sig-badge--neutral"),
        "the quiet badge rule is missing from App.css; `unknown` would render unstyled"
    );
    assert!(
        !neutral
            .iter()
            .any(|(prop, value)| prop == "background" && value.contains("#e8f5ec")),
        "the neutral badge must not share the green background: `unknown` is a fact, not a pass"
    );
}

/// The component must take the green class from the backend's boolean, never from the state string.
/// Interpolating the string was a real defect during development: a response saying `valid` with
/// `isGreen: false` still rendered the green class, which is the one thing D-SG7 forbids.
#[test]
fn the_badge_colour_comes_from_the_backend_boolean() {
    let source = frontend_file("src/components/SignatureBadge.tsx");
    let start = source
        .find("const modifier")
        .expect("the colour decision must be a single named binding");
    let end = source[start..]
        .find(';')
        .expect("the binding must end in a semicolon");
    let decision = &source[start..start + end];
    assert!(
        decision.contains("badge.isGreen"),
        "the colour must be decided by `isGreen`, not by the state string: {decision}"
    );
    assert!(
        !decision.contains("badge.badge"),
        "the state string may label the badge but must not choose its colour: {decision}"
    );
}

/// The same defect class that hid `sign_save`: a surface that exists, is tested, and is never
/// mounted. The badge guard next to this one was written after an unreachable command was found; this
/// is the same question asked about the surface that *creates* signatures.
///
/// The trigger and the dialog are checked separately because they are the two halves that can drift:
/// a button with no dialog, or a dialog nothing opens.
///
/// **P3.9.2 moved the `certificate` card's surface to the signing ceremony panel**, so the tool
/// host names `<SigningCeremonyPanel`, and the confirm-seal `SignDialog` lives inside that panel
/// rather than directly in the pane. The guard checks that chain: `App` mounts `EditorPane`,
/// `EditorPane` renders the ceremony panel, and the panel renders the dialog. The end-to-end
/// claim ("click the card, press Sign…, the dialog appears") is the mounted case in
/// `src/App.protect-sign.test.tsx`, which a source scan cannot replace.
#[test]
fn the_sign_dialog_is_mounted_in_the_app_not_only_imported() {
    let pane = frontend_file("src/components/EditorPane.tsx");
    let pane_body = without_import_lines(&pane);
    assert!(
        pane_body.contains("<SigningCeremonyPanel"),
        "the tool-settings host never renders `<SigningCeremonyPanel`, so a user has no way to \
         reach the signing ceremony -- the same unreachable-surface defect `sign_save` had"
    );
    assert!(
        !pane_body.contains("<SignDialog"),
        "SignDialog is mounted directly in the pane, bypassing the ceremony panel that owns it"
    );

    let panel = frontend_file("src/components/SigningCeremonyPanel.tsx");
    let panel_body = without_import_lines(&panel);
    assert!(
        panel_body.contains("<SignDialog"),
        "the signing ceremony panel never renders `<SignDialog`, so the confirm-seal step is \
         unreachable from the panel that leads into it"
    );

    let app = frontend_file("src/App.tsx");
    let app_body = without_import_lines(&app);
    assert!(
        app_body.contains("<EditorPane"),
        "App.tsx never mounts the tool-settings host, so the panel -- and the Sign trigger inside \
         it -- is on no path a user can reach; the host's own render is not evidence that the \
         shell mounted it"
    );
}

/// `sign_document` is the command the dialog calls. It takes a PKCS#12 **path**; the certificate
/// listing reports **DER hex**. Passing the hex where the path belongs type-checks and fails only at
/// runtime, so the dialog must not send a certificate's `derHex` as `pfxPath`.
#[test]
fn the_sign_dialog_sends_a_certificate_file_path_not_a_certificate_blob() {
    let dialog = frontend_file("src/components/SignDialog.tsx");
    let without_comments: String = dialog
        .lines()
        .filter(|line| !line.trim_start().starts_with("//") && !line.trim_start().starts_with("*"))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        without_comments.contains("pfxPath,"),
        "the dialog must pass a `pfxPath` to sign_document"
    );
    // Every `pfxPath` assignment is inspected, not one spelling of the defect. The first version of
    // this guard matched `pfxPath: chosen.derHex` exactly and missed `pfxPath: chosen?.derHex ?? ""`,
    // which is the same bug with optional chaining -- a guard that only knows one spelling is a guard
    // that a refactor walks straight past.
    for line in without_comments.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("pfxPath:") {
            assert!(
                !rest.contains("derHex"),
                "a certificate's DER blob is not a file path; sending it as `pfxPath` compiles and \
                 fails only at the point of use: {line}"
            );
        }
    }
    // P3.9.2: the store is a selectable identity now, through its own command. The DER hex must
    // travel as `certificateDerHex`, never be dressed up as a file path.
    assert!(
        without_comments.contains("await signDocumentWithStoreCertificate("),
        "the dialog must send a store certificate through its own command at the call site, \
         not merely import it"
    );
    assert!(
        without_comments.contains("certificateDerHex: selectedStore"),
        "the store certificate's DER hex must be sent as `certificateDerHex`"
    );
}

/// D-SG6: the level is an explicit choice, so the dialog must not default to a certification level.
/// `useState<number | null>(null)` is the approval default; a `0` or a `1` there would make every
/// signature a certification and silently restrict the user's own later edits.
#[test]
fn the_sign_dialog_defaults_to_an_approval_signature_not_to_a_level() {
    let dialog = frontend_file("src/components/SignDialog.tsx");
    assert!(
        dialog.contains("useState<number | null>(null)"),
        "the certification level must default to `null` (an approval signature); a numeric default \
         is an implicit DocMDP level, which D-SG6 forbids"
    );
}

// ---------------------------------------------------------------------------------------------
// The tab strip's active/inactive distinction (P3.6 S1.3)
// ---------------------------------------------------------------------------------------------

/// The declarations of the rule whose selector list is exactly `selector`.
///
/// [`rule_containing`] is a substring match, which is right for a needle that appears in one rule
/// only. The tab rules are not like that: `.tab` is a prefix of `.tab-strip`, `.tab-label` and
/// `.tab-close`, so a substring scan for `.tab` finds `.tab-strip` first and answers about the
/// wrong rule. An exact match on the selector is what tells `.tab` from its own descendants.
fn declarations_of_rule(css: &str, selector: &str) -> Vec<(String, String)> {
    for block in css.split('}') {
        let Some((selectors, body)) = block.split_once('{') else {
            continue;
        };
        let matches = selectors
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with("/*") && !line.starts_with('*'))
            .any(|line| line.split(',').map(str::trim).any(|part| part == selector));
        if !matches {
            continue;
        }
        return body
            .split(';')
            .filter_map(|decl| {
                let (prop, value) = decl.split_once(':')?;
                Some((prop.trim().to_string(), value.trim().to_string()))
            })
            .collect();
    }
    panic!("no rule in App.css has the selector `{selector}`");
}

/// Design §2, measured in shot 08: the tab in use is light and raised, the others are grey. The
/// stylesheet is what carries that, and a stylesheet is exactly the kind of thing a later edit
/// removes without any Rust test noticing -- the strip would still mount and still be a tablist.
///
/// Asserted as a *difference* between `.tab` and `.tab.active` rather than as two absolutes: the
/// rule is "active is distinguishable from inactive", and a rule that sets the same background on
/// both satisfies any check that only looks for the properties' presence.
#[test]
fn the_active_tab_is_styled_differently_from_the_inactive_ones() {
    let css = app_css();
    let base = declarations_of_rule(&css, ".tab");
    let active = declarations_of_rule(&css, ".tab.active");

    let base_bg = declaration(&base, "background");
    let active_bg = declaration(&active, "background");
    assert!(
        active_bg.is_some(),
        "`.tab.active` must set a background; without one the selected tab is indistinguishable \
         from the rest. Declarations: {active:?}"
    );
    assert_ne!(
        base_bg, active_bg,
        "the active tab's background equals the inactive tab's, so the strip cannot show which \
         document is in use"
    );

    // `font-weight` on the active rule is the second, redundant cue the design uses, so a
    // background that happens to match the base still leaves a visible difference.
    assert!(
        declaration(&active, "font-weight").is_some(),
        "`.tab.active` must also set a font-weight; the design uses two cues, and losing one \
         weakens the distinction to a colour a theme may override"
    );
}

/// The favourite control is a button *inside* the tab, and it must look like a control rather than
/// plain text. Pinned because "the star renders" is already covered by the mounted test; this is
/// the part a stylesheet edit can remove while every behavioural test stays green.
#[test]
fn the_tab_favourite_control_has_a_rule() {
    let css = app_css();
    let decls = declarations_of_rule(&css, ".tab-favourite");
    assert!(
        declaration(&decls, "cursor").is_some(),
        "the tab favourite must declare a cursor, or it reads as decoration rather than a \
         control. Declarations: {decls:?}"
    );
}

// ---------------------------------------------------------------------------------------------
// The tool rail (P3.6 S2.1)
// ---------------------------------------------------------------------------------------------

/// The rail's active mode must be visually distinct from an inactive one, and must say so with
/// more than one cue. The same reasoning as the active-tab guard: the rail is the surface that
/// tells the user which mode owns the page, so an edit that removes the distinction leaves every
/// mounted test green while the rail stops showing what a drag will do.
#[test]
fn the_active_rail_mode_is_styled_differently_from_the_inactive_ones() {
    let css = app_css();
    let base = declarations_of_rule(&css, ".tool-rail-icon");
    let active = declarations_of_rule(&css, ".tool-rail-icon[aria-pressed=\"true\"]");

    let base_bg = declaration(&base, "background");
    let active_bg = declaration(&active, "background");
    assert!(
        active_bg.is_some(),
        "the active rail mode must set a background; without one no mode reads as in force. \
         Declarations: {active:?}"
    );
    assert_ne!(
        base_bg, active_bg,
        "the active rail mode's background equals an inactive icon's, so the rail cannot show \
         which mode owns the page"
    );
    // The second, redundant cue: a themed background alone could match the base in another theme.
    assert!(
        declaration(&active, "color").is_some(),
        "the active rail mode must also set a colour, so the distinction survives a theme that \
         overrides the background"
    );
}

/// The rail sits beside the page, not in the scrolling properties column. `.viewer-with-rail` is
/// what holds it there, and it must be a row: a `flex-direction` of `column` would put the modes
/// above the page and change the layout the design calls for.
#[test]
fn the_rail_holder_lays_the_modes_out_beside_the_viewer() {
    let css = app_css();
    let holder = declarations_of_rule(&css, ".viewer-with-rail");
    assert_eq!(
        declaration(&holder, "display"),
        Some("flex"),
        "the rail holder must be a flex row. Declarations: {holder:?}"
    );
    assert_ne!(
        declaration(&holder, "flex-direction"),
        Some("column"),
        "the rail holder must not stack; the rail belongs beside the viewer, not above it"
    );
    // The rail itself is a fixed-width column, so it resizes the page rather than floating over it
    // (design §2). A shrinkable rail would compress instead of holding its width.
    let rail = declarations_of_rule(&css, ".tool-rail");
    assert_eq!(
        declaration(&rail, "flex-shrink"),
        Some("0"),
        "the rail must not shrink; it is a fixed column beside the page. Declarations: {rail:?}"
    );
}

/// The settings panel names the rail's mode, and the name is a *statement*, not a control
/// (P3.6 S2.3, design §1). It must therefore read as muted text: an accent background here
/// would make the label look like the pressed state the rail owns, and a user who clicked it
/// looking for a mode switch would find nothing happens.
///
/// The inverse is guarded too: the flat palette's selected-button rule is gone, so its styling
/// cannot outlive the buttons and make a later re-add look finished. Both halves are read from
/// the stylesheet the app ships, because a rule that is deleted renders nothing and fails no
/// mounted test.
#[test]
fn the_settings_panel_names_the_mode_without_looking_like_a_mode_switch() {
    let css = app_css();
    let label = declarations_of_rule(&css, ".editor-style-mode");

    assert!(
        declaration(&label, "color").is_some(),
        "the settings label must set a colour, so it reads as muted chrome rather than body \
         text. Declarations: {label:?}"
    );
    assert!(
        declaration(&label, "background").is_none(),
        "the settings label must not carry a background; an accent here would imitate the rail's \
         pressed state. Declarations: {label:?}"
    );

    // The removed palette's rule must not survive. `.editor-tools` no longer names any element,
    // so a rule for it is dead chrome that a future edit could resurrect by re-adding the class.
    // Matched as a class *token inside a selector*, not as a substring: comments in this file name
    // the old class in the past tense, and `.editor-tools-extra` is a different class.
    assert!(
        !any_rule_styles(&css, ".editor-tools"),
        "a rule that styles the flat palette's `.editor-tools` survives in App.css; S2.3 removed \
         the palette, so its styling must go with it"
    );
}

/// `any_rule_styles` decides whether the palette's selector survived, so a parser that silently
/// stops recognising rules would make the guard pass on a stylesheet that still styles the
/// palette. Fed crafted samples in both shapes: a real rule, a descendant selector (the shape a
/// first version missed -- `cargo test` stayed green while the mutant was in the file), a comment,
/// and a longer class that only shares the prefix.
#[test]
fn the_rule_parser_finds_a_rule_and_ignores_a_comment() {
    let css = ".editor-tools {\n  gap: 1px;\n}";
    assert!(
        any_rule_styles(css, ".editor-tools"),
        "a plain rule must be found"
    );

    let list = ".editor-tools,\n.editor-actions {\n  display: flex;\n}";
    assert!(
        any_rule_styles(list, ".editor-tools"),
        "a selector in a list must be found"
    );

    let descendant = ".editor-tools button[aria-pressed=\"true\"] {\n  background: red;\n}";
    assert!(
        any_rule_styles(descendant, ".editor-tools"),
        "a descendant selector styles the palette too, so it must be found"
    );

    let comment = "/* the old .editor-tools rule is gone */\n.a { color: red; }";
    assert!(
        !any_rule_styles(comment, ".editor-tools"),
        "a mention in a comment is not a rule; this stylesheet's own notes name the removed class"
    );

    let prefix = ".editor-tools-extra {\n  gap: 1px;\n}";
    assert!(
        !any_rule_styles(prefix, ".editor-tools"),
        "a longer class that shares the prefix is a different selector"
    );
}

/// Whether any rule in `css` styles `class`, where `class` is a class token such as
/// `.editor-tools`.
///
/// A class is matched as a *token*: `.editor-tools button` and `.editor-tools:hover` both style
/// the palette, while `.editor-tools-extra` does not and a comment is not a rule. Comments are
/// stripped first so a note about a removed selector cannot masquerade as one.
fn any_rule_styles(css: &str, class: &str) -> bool {
    strip_comments(css).split('}').any(|block| {
        let Some((selectors, _)) = block.split_once('{') else {
            return false;
        };
        selectors
            .split(',')
            .any(|selector| selector_has_class(selector, class))
    })
}

/// Strips `/* ... */` comments, so selectors can be read without their surrounding prose.
fn strip_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        match rest[start + 2..].find("*/") {
            Some(end) => rest = &rest[start + 2 + end + 2..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

/// Whether `selector` contains `class` as a complete class token. The character after the name
/// must end it -- not a name character (`-`, `_`, alphanumeric) -- so `.editor-tools-extra` and
/// `.editor-tools2` are different classes, while `.editor-tools:hover`, `.editor-tools .x` and
/// `.editor-tools` itself are not.
fn selector_has_class(selector: &str, class: &str) -> bool {
    let mut rest = selector;
    while let Some(at) = rest.find(class) {
        let after = &rest[at + class.len()..];
        let ends = after
            .chars()
            .next()
            .is_none_or(|next| !(next.is_alphanumeric() || next == '-' || next == '_'));
        if ends {
            return true;
        }
        rest = after;
    }
    false
}

// ---------------------------------------------------------------------------------------------
// The page area's three behaviours: a pane *resizes* the page (P3.6 S3.1, design §2)
// ---------------------------------------------------------------------------------------------

/// Design §2 gives the page area three behaviours and keeps them apart: a pane **resizes** the
/// page, a floating menu **overlays** it, a banner sits **above** it. Before S3.1 DocuPro had
/// only the first and used it for nothing -- `CommentPane` was a block below the viewer in the
/// scrolling `.content` column, so its width never reached the page.
///
/// The structural half -- that the pane and the page column are siblings in one row -- is proven
/// by `src/App.document-view.test.tsx`, which mounts the app. What a mounted test cannot see is
/// the *mechanism*: jsdom does not lay out, so "the page narrows" is a flex fact, and this reads
/// it from the stylesheet. The row must be a flex row; the page column must be the flexible
/// member (`flex: 1` with `min-width: 0`, or the page refuses to shrink below its raster); and
/// the pane must be a fixed-width column that does not shrink, so it keeps its width and the page
/// gives up the difference.
///
/// Mutation pair (each in `App.css`, the file this reads): `.document-view` `flex-direction:
/// column` (CAUGHT -- the row stops resizing), `.page-column` `flex: 1` removed (CAUGHT -- the
/// column no longer takes the remaining width), `.comment-pane` `flex-shrink: 0` -> `1`
/// (CAUGHT -- the pane compresses instead of holding its width).
#[test]
fn an_open_pane_resizes_the_page_rather_than_landing_below_it() {
    let css = app_css();

    // The row. A `column` here is the old stacked layout with new class names: the pane would be
    // below the page again and the page would keep its full width.
    let row = declarations_of_rule(&css, ".document-view");
    assert_eq!(
        declaration(&row, "display"),
        Some("flex"),
        "the page area must be a flex row so a pane and the page share it. Declarations: {row:?}"
    );
    assert_ne!(
        declaration(&row, "flex-direction"),
        Some("column"),
        "a column stacks the pane below the page, which is the defect S3.1 removes"
    );

    // The page column: the member that gives up width. `min-width: 0` is not decoration --
    // a flex item defaults to `min-width: auto`, so without it the page refuses to shrink below
    // its rendered width and the pane pushes the column wider or overflows instead of narrowing
    // the page.
    let column = declarations_of_rule(&css, ".page-column");
    assert_eq!(
        declaration(&column, "flex"),
        Some("1"),
        "the page column must be the flexible member so it takes the width the pane leaves. \
         Declarations: {column:?}"
    );
    assert_eq!(
        declaration(&column, "min-width"),
        Some("0"),
        "the page column needs `min-width: 0`; a flex item's auto minimum would stop it narrowing \
         below the page's raster width, so the pane would not resize it. Declarations: {column:?}"
    );

    // The pane: fixed width, and it keeps it. A shrinkable pane would compress as the page column
    // grew, so the page would not give up exactly the pane's width.
    let pane = declarations_of_rule(&css, ".comment-pane");
    assert_eq!(
        declaration(&pane, "flex-shrink"),
        Some("0"),
        "the pane must not shrink; it is a fixed column and the page gives up its width. \
         Declarations: {pane:?}"
    );
    let width = declaration(&pane, "width").unwrap_or_else(|| {
        panic!("the pane must declare a width to subtract from the page. Declarations: {pane:?}")
    });
    assert!(
        width.ends_with("px"),
        "the pane's width must be an absolute length (`px`), not `{width}`: a relative width makes \
         the page's narrowing depend on the window rather than the pane"
    );

    // And it must be *in flow*, not floating over the page: `resizes` is the opposite of
    // `overlays` (S3.2), and an absolutely positioned pane would cover the page instead.
    let position = declaration(&pane, "position");
    assert!(
        position.is_none() || position == Some("relative"),
        "the pane must stay in flow; `position: {position:?}` would overlay the page, which is \
         S3.2's behaviour, not S3.1's"
    );
}

/// `.document-view` is a *class token* the guard above depends on, so the stylesheet must carry a
/// rule for it at all. Folded into the guard above by construction (it panics on a missing rule),
/// but kept legible here as the reason the mounted test and this guard name the same class.
#[test]
fn the_rule_parser_finds_one_rule_among_many_and_ignores_comments() {
    // `declarations_of_rule` is exact-selector, so `.document-view` must not be confused with a
    // longer class that shares its prefix -- the same hazard `.tab` had against `.tab-strip`.
    let sample = ".document-view {\n  display: flex;\n}\n.document-view-extra {\n  gap: 1px;\n}";
    let decls = declarations_of_rule(sample, ".document-view");
    assert_eq!(declaration(&decls, "display"), Some("flex"));

    // A comment naming a selector is not that selector.
    let commented = "/* .page-column {\n  flex: 1;\n} */\n.other {\n  color: red;\n}";
    assert!(
        !any_rule_styles(commented, ".page-column"),
        "a selector inside a block comment is not a rule"
    );
}

/// The page notice **overlays** the page (P3.6 S3.2, design §2).
///
/// Design §2 keeps the page area's three behaviours apart: a pane **resizes** the page (S3.1), a
/// floating surface **overlays** it, and a banner sits **above** it (S3.3). S3.1 proved its half in
/// `an_open_pane_resizes_the_page_rather_than_landing_below_it`; this is the overlaying half.
///
/// A mounted test (`src/App.page-toast.test.tsx`) proves the notice is a descendant of the page
/// stage rather than a sibling of it in the scrolling column. What jsdom cannot see is the
/// *mechanism* that makes "descendant" mean "overlays": `position: absolute` takes the box out of
/// flow, so it neither moves the raster nor adds a line to the column. Every other value --
/// `static`, `relative`, `sticky` -- leaves the notice in flow, where it either lands below the
/// page (the defect this step removes) or shifts it. So the guard names the one declaration whose
/// absence is the defect.
///
/// Mutation pair (each in `App.css`, the file this reads): `.page-toast` `position: absolute`
/// removed (CAUGHT -- "leaves layout untouched" stops holding), and the rule deleted entirely
/// (CAUGHT -- the selector no longer exists, so `declarations_of_rule` panics).
#[test]
fn the_page_notice_overlays_the_page_rather_than_sitting_in_its_layout() {
    let css = app_css();

    // A rule at all: `declarations_of_rule` panics if `.page-toast` has none, which is the
    // "notice exists in the tree but has no styles" shape -- it would flow below the page.
    let toast = declarations_of_rule(&css, ".page-toast");
    assert_eq!(
        declaration(&toast, "position"),
        Some("absolute"),
        "the page notice must be `position: absolute` so it overlays the page and leaves the \
         page's layout untouched; any in-flow value puts it back below the raster, which is the \
         defect S3.2 removes. Declarations: {toast:?}"
    );

    // And it must not take clicks meant for the page beneath it: a notice is read, not operated,
    // so a passive surface is the honest default. Without this an overlaying box would swallow a
    // press in the region it covers -- the opposite of "leaves layout untouched" for a pointer.
    assert_eq!(
        declaration(&toast, "pointer-events"),
        Some("none"),
        "an overlaying notice must pass the pointer through; otherwise it blocks the page it is \
         describing. Declarations: {toast:?}"
    );
}

// ---------------------------------------------------------------------------------------------
// The page area's three behaviours: a banner sits *above* the page (P3.6 S3.3, design §2)
// ---------------------------------------------------------------------------------------------

/// Design §2's third page-area behaviour: a banner sits **above** the page and shrinks it. This is
/// the contrast to the other two -- a pane *resizes* the page sideways (S3.1) and a floating
/// surface *overlays* it without touching layout (S3.2).
///
/// The defect S3.3 removes: the password-protected read-only notice (`.encrypted-banner`) was the
/// first child of `.viewer-canvas`, the box that **scrolls**. That is not "above the page area", it
/// is "at the top of the page's scroll range" -- scroll a zoomed page down and the sentence
/// explaining why the document is read-only leaves the view, and it takes a line of the scroll
/// instead of shrinking the visible page. It looks correct only until you scroll.
///
/// The structural half -- that the banner is a sibling of the scrolling canvas, above it in the
/// viewer column -- is proven by `src/App.page-banner.test.tsx`, which mounts the app. jsdom does
/// not lay out, so the *mechanism* by which "sibling above" becomes "shrinks the page" is this
/// stylesheet fact: the banner does not shrink (`flex-shrink: 0`, so it keeps its full height and
/// the page gives up the difference) and the page area is the flexible member (`flex: 1`). Without
/// the pair the banner would compress into its own text or the page would overflow the column
/// instead of shrinking.
///
/// Mutation pair (each in `App.css`, the file this reads): `.encrypted-banner` `flex-shrink: 0`
/// removed or set to `1` (CAUGHT -- the banner compresses instead of the page), and
/// `.viewer-canvas` `flex: 1` removed (CAUGHT -- the page area stops taking the remaining height,
/// so "above" no longer shrinks anything).
#[test]
fn the_banner_sits_above_the_page_and_shrinks_it() {
    let css = app_css();

    // A rule at all: `declarations_of_rule` panics when `.encrypted-banner` has none, which is the
    // "banner rendered but unstyled" shape -- it would then size to its text and neither sit as a
    // distinct strip nor hold its height as the column sizes.
    let banner = declarations_of_rule(&css, ".encrypted-banner");
    assert_eq!(
        declaration(&banner, "flex-shrink"),
        Some("0"),
        "the banner above the page must not shrink; a shrinkable banner compresses its own text as \
         the page grows instead of taking height from it, which is the opposite of 'sits above and \
         shrinks the page'. Declarations: {banner:?}"
    );

    // And the page area is the flexible member it takes that height from. Without `flex: 1` on the
    // scrolling canvas the banner's height comes from somewhere else -- the column overflows --
    // and "above" stops meaning "shrinks the page".
    let canvas = declarations_of_rule(&css, ".viewer-canvas");
    assert_eq!(
        declaration(&canvas, "flex"),
        Some("1"),
        "the page area must be the flexible member of the viewer column so the banner above it \
         takes height from the page. Declarations: {canvas:?}"
    );
}

// ---------------------------------------------------------------------------------------------
// The All tools catalogue is a flat grid under a search field (P3.6 S4.1, design §3)
// ---------------------------------------------------------------------------------------------

/// Design §3 asks for the catalogue as a **flat grid**, with the **search field above it**. jsdom
/// cannot lay out, so the mounted test (`src/App.all-tools.test.tsx`) proves the *structure* it can
/// see -- one list, every card a direct child, no heading between them, the field before the grid
/// in document order -- and this guard proves the *mechanism* the structure depends on: the grid is
/// `display: grid` and the list markers are gone (a `list-style` disc on a grid item reads as a
/// nested list), while the search field is a block above it rather than an item inside the grid.
///
/// A flat grid that fell back to `display: block` with `list-style: disc` would look like the panel
/// stack this shell replaces; that is the defect this catches.
///
/// Mutation pair (each in `App.css`, the file this reads): `.all-tools-grid` `display: grid` ->
/// `block` (CAUGHT -- it stops being a grid), and `.all-tools-search` `display: block` -> `inline`
/// (CAUGHT -- the field no longer sits on its own line above the grid).
#[test]
fn the_catalogue_is_a_flat_grid_under_a_search_field() {
    let css = app_css();

    let grid = declarations_of_rule(&css, ".all-tools-grid");
    assert_eq!(
        declaration(&grid, "display"),
        Some("grid"),
        "the catalogue must be a grid; a block list of cards is the stacked column the shell \
         replaces. Declarations: {grid:?}"
    );
    assert_eq!(
        declaration(&grid, "list-style"),
        Some("none"),
        "the grid must drop its list markers; a disc per card reads as a nested list, not a flat \
         grid. Declarations: {grid:?}"
    );

    let search = declarations_of_rule(&css, ".all-tools-search");
    assert_eq!(
        declaration(&search, "display"),
        Some("block"),
        "the search field must be a block above the grid, so it filters what is below it rather \
         than flowing beside the first card. Declarations: {search:?}"
    );
}

// ---------------------------------------------------------------------------------------------
// Focus mode keeps the tool catalogue (P3.7d D-2)
// ---------------------------------------------------------------------------------------------

/// Hiding the side panels is a *reading* choice; it must not take the tool catalogue away.
///
/// ## The defect this catches
///
/// `.workspace.chrome-hidden` is the focus-mode rule. `docs/UX-DESIGN.md` §2.1 scopes it to the
/// **Library sidebar, the Search sidebar and the metadata block — nothing else**, because those
/// are reference material while the page is what is being read. P3.6 S1.2 added `.tools-panel` to
/// that same `display: none` list, and the tool panel is the surface both the `All tools` tab and
/// the Menu's `All tools` item open. So in focus mode those controls *worked* — they set
/// `toolsPanelOpen`, the panel rendered — and it was hidden by CSS. The catalogue and every tool
/// panel became unreachable with no error to explain why.
///
/// This is the same shape as P3.4: the control and the state are correct, and the thing the user
/// needed is on screen only in the DOM.
///
/// ## Why this reads `App.css`
///
/// jsdom has no layout engine, so a mounted test cannot see `display: none`; it sees the panel in
/// the tree whether or not a browser would paint it. The mounted half of D-2
/// (`src/App.focus-tools.test.tsx`) proves the entry points exist in focus mode; this proves the
/// panel they open is not styled away. The two are different defects and neither implies the other.
///
/// Mutation pair (in `App.css`, the file this reads — not in this test): re-add
/// `.workspace.chrome-hidden .tools-panel` to the hide rule → the negative assertion dies by
/// selector; remove it → green. The positive half (the library and search columns *are* hidden)
/// makes a mutant that gutted the whole focus rule fail here too, rather than passing because
/// nothing was hidden at all.
#[test]
fn the_focus_mode_still_hides_the_panes_but_not_the_tool_panel() {
    let css = strip_comments(&app_css());

    // Precondition, asserted rather than assumed: focus mode really does hide the two reading
    // panes. If it did not, "the tool panel is not hidden" would be true of a rule that hides
    // nothing, which is the vacuous-pass shape this file exists to avoid.
    let sidebar = declarations_of_rule(&css, ".workspace.chrome-hidden .sidebar");
    assert_eq!(
        declaration(&sidebar, "display"),
        Some("none"),
        "focus mode must still hide the Library sidebar; that is the reading choice D-2 must not \
         take away. Declarations: {sidebar:?}"
    );
    let search = declarations_of_rule(&css, ".workspace.chrome-hidden .search-sidebar");
    assert_eq!(
        declaration(&search, "display"),
        Some("none"),
        "focus mode must still hide the Search sidebar. Declarations: {search:?}"
    );

    // The load-bearing assertion: no rule that hides something *inside the workspace while focus
    // mode is on* may name `.tools-panel`. Checked per selector token, so a rule that hides the
    // whole workspace (`*`) would count too, not only the exact class.
    let offending: Vec<String> = css
        .split('}')
        .filter_map(|block| {
            let (selectors, body) = block.split_once('{')?;
            let hides = body.split(';').any(|decl| {
                decl.split_once(':')
                    .is_some_and(|(prop, value)| prop.trim() == "display" && value.trim() == "none")
            });
            if !hides {
                return None;
            }
            selectors
                .split(',')
                .map(str::trim)
                .find(|selector| {
                    selector.contains(".chrome-hidden")
                        && selector_has_class(selector, "tools-panel")
                })
                .map(str::to_string)
        })
        .collect();

    assert!(
        offending.is_empty(),
        "focus mode hides the tool panel via {offending:?}. Hiding the side panels is a reading \
         choice and must not take the catalogue away: the `All tools` tab and the Menu both open \
         `.tools-panel`, so `display: none` here makes the control succeed and the panel invisible \
         (P3.4 class). Keep the rule on `.sidebar`, `.search-sidebar` and `.metadata` only."
    );
}

// ---------------------------------------------------------------------------------------------
// Every `var(--name)` in `App.css` must resolve (P3.7d D-6)
// ---------------------------------------------------------------------------------------------

/// The two theme blocks of `tokens.css`, one set of custom-property names each.
///
/// A token defined in only one block is the same defect one theme over: the declaration is valid
/// in that theme and falls back to `initial` in the other. So the sets are kept apart rather than
/// unioned -- the guard below asks every used name of *every* block.
fn theme_token_sets(css: &str) -> Vec<BTreeSet<String>> {
    let css = strip_comments(css);
    let mut sets = Vec::new();
    for block in css.split('}') {
        let Some((selectors, body)) = block.split_once('{') else {
            continue;
        };
        if !selectors.contains(":root") {
            continue;
        }
        sets.push(
            body.split(';')
                .filter_map(|decl| {
                    let (prop, _) = decl.split_once(':')?;
                    let prop = prop.trim();
                    prop.starts_with("--").then(|| prop.to_string())
                })
                .collect(),
        );
    }
    sets
}

/// Every `var(--name)` in `css`, each paired with whether that call supplies a fallback.
///
/// The matching close paren is found by depth so a fallback containing a function
/// (`var(--x, rgba(0, 0, 0, .5))`) is not cut at its first comma. A fallback is resolution: the
/// declaration stays valid when the token is absent, so the caller does not need the name
/// defined. Comments are stripped, because this stylesheet names removed tokens in prose.
fn var_references(css: &str) -> Vec<(String, bool)> {
    let css = strip_comments(css);
    let mut out = Vec::new();
    let mut rest = css.as_str();
    while let Some(at) = rest.find("var(") {
        let open = at + "var(".len();
        let mut depth = 0usize;
        let mut close = None;
        for (offset, ch) in rest[open..].char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    if depth == 0 {
                        close = Some(open + offset);
                        break;
                    }
                    depth -= 1;
                }
                _ => {}
            }
        }
        let Some(close) = close else {
            break;
        };
        let inner = &rest[open..close];
        let mut depth = 0usize;
        let mut comma = None;
        for (offset, ch) in inner.char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => depth -= 1,
                ',' if depth == 0 => {
                    comma = Some(offset);
                    break;
                }
                _ => {}
            }
        }
        let (name, has_fallback) = match comma {
            Some(offset) => (&inner[..offset], true),
            None => (inner, false),
        };
        let name = name.trim();
        if name.starts_with("--") {
            out.push((name.to_string(), has_fallback));
        }
        rest = &rest[close + 1..];
    }
    out
}

/// The defect this closes: `.protect-dialog` set `background: var(--surface)`, and no file
/// defined `--surface`. A `var()` whose name is undefined makes the declaration **invalid at
/// computed-value time**, so the dialog fell back to `background: initial` and was transparent --
/// the page text painted through it. Reported on the 1.6.2 build as "completely translucent and
/// unworkable".
///
/// No mounted test can see this: the element exists, has its class, and is in the document. The
/// missing property only exists in the cascade. So the check reads both stylesheets.
///
/// Mutation (in `App.css`, the file this reads): add `color: var(--ghost)` to any rule -> fails
/// naming `--ghost`. Also caught: defining a used token in only one theme block.
#[test]
fn every_variable_app_css_uses_resolves_in_tokens_css() {
    let themes = theme_token_sets(&frontend_file("src/theme/tokens.css"));
    assert!(
        themes.len() >= 2,
        "tokens.css must define a light and a dark theme block; found {themes:?}. A guard that \
         compares against one empty set would fail for the wrong reason."
    );

    let references = var_references(&app_css());
    assert!(
        references.len() > 100,
        "the var() parser found only {} references in App.css; a parser that finds nothing \
         cannot fail, so it is asserted rather than assumed",
        references.len()
    );

    let mut offenders: BTreeSet<String> = BTreeSet::new();
    for (name, has_fallback) in &references {
        if *has_fallback {
            continue;
        }
        for (theme, tokens) in themes.iter().enumerate() {
            if !tokens.contains(name) {
                offenders.insert(format!("{name} (undefined in theme block {theme})"));
            }
        }
    }

    assert!(
        offenders.is_empty(),
        "App.css uses custom properties that nothing defines: {offenders:?}. A declaration whose \
         var() does not resolve is invalid at computed-value time and falls back to `initial` -- \
         a transparent background for `.protect-dialog` was D-6, and it is invisible to every \
         mounted test because the element still exists. Use a token `tokens.css` defines in both \
         themes or give the var() a fallback."
    );
}

/// The parser half, fed the defect shape deliberately: a broken parser must fail here rather than
/// silently returning "nothing found" and reporting the stylesheet clean.
#[test]
fn the_var_parser_reports_a_missing_token_and_accepts_a_fallback() {
    let themes = theme_token_sets(
        ":root {\n  --bg: #fff;\n}\n:root[data-theme=\"dark\"] {\n  --bg: #000;\n}\n",
    );
    assert_eq!(themes.len(), 2, "two theme blocks must parse as two sets");
    assert!(themes[0].contains("--bg") && themes[1].contains("--bg"));

    assert_eq!(
        var_references(".a { background: var(--ghost); }"),
        vec![("--ghost".to_string(), false)],
        "the D-6 shape is a var() with no fallback and no definition"
    );
    assert_eq!(
        var_references(".b { color: var(--missing, #123456); } .c { color: var(--bg); }"),
        vec![("--missing".to_string(), true), ("--bg".to_string(), false)],
        "a fallback resolves the call, so it is not reported"
    );
    assert_eq!(
        var_references(".d { color: var(--ghost, rgba(0, 0, 0, 0.5)); }"),
        vec![("--ghost".to_string(), true)],
        "commas inside the fallback function must not be read as the name/fallback separator"
    );
    assert_eq!(
        var_references("/* var(--ghost) in a note is not a declaration */ .e { color: red; }"),
        Vec::new(),
        "comments are stripped first, so a removed token named in prose cannot report a defect"
    );
}

/// The user-visible property itself, not only the general rule: the Protect dialog must paint an
/// opaque surface. `background: transparent` would satisfy the resolution guard and still leave
/// the page text showing through the dialog, which is the reported defect.
#[test]
fn the_protect_dialog_paints_an_opaque_background() {
    let dialog = declarations_of_rule(&strip_comments(&app_css()), ".protect-dialog");
    let background = declaration(&dialog, "background");
    let background = background.unwrap_or_else(|| {
        panic!(
            "`.protect-dialog` sets no background at all; without one it is transparent and the \
             page text paints through it (D-6)"
        )
    });
    assert!(
        !matches!(background, "transparent" | "none" | "initial" | "inherit"),
        "`.protect-dialog` background is `{background}`, which is see-through; the dialog must \
         paint a surface so it can be read and used"
    );
    let themes = theme_token_sets(&frontend_file("src/theme/tokens.css"));
    let Some(name) = background
        .strip_prefix("var(")
        .and_then(|rest| rest.split([')', ',']).next())
        .map(str::trim)
    else {
        return; // A literal colour or gradient is opaque by construction.
    };
    assert!(
        name.starts_with("--"),
        "unexpected background value `{background}`"
    );
    for (theme, tokens) in themes.iter().enumerate() {
        assert!(
            tokens.contains(name),
            "`.protect-dialog` backgrounds with `{name}`, which theme block {theme} does not \
             define; in that theme the declaration is invalid and the dialog is transparent"
        );
    }
}

/// P3.18.4 D8: one visible focus ring for every control, a darkened light-theme muted token
/// (at least 4.5:1 on the hover/selected background `#eceef2`), and a disabled token in place
/// of the old `opacity` wash-out.
///
/// Mutation pair (in `App.css` / `tokens.css`, the files this reads): remove the `:focus-visible`
/// outline -> fails on the outline assertion; restore `--text-muted: #6b7280` -> fails on the
/// token assertion; re-add `opacity: 0.6` to `button:disabled` -> fails on the opacity assertion.
#[test]
fn the_focus_and_disabled_tokens_are_defined() {
    let css = frontend_file("src/App.css");
    let tokens = frontend_file("src/theme/tokens.css");

    let ring = declarations_of_rule(&css, ":focus-visible");
    let outline = ring
        .iter()
        .find(|(prop, _)| prop == "outline")
        .map(|(_, value)| value.as_str())
        .unwrap_or_else(|| panic!("no global `:focus-visible` rule in App.css: {ring:?}"));
    assert!(
        outline.contains("var(--accent)"),
        "the focus ring outline is `{outline}`, not the accent token; a ring in a fixed colour \
         would disappear in one theme"
    );

    assert!(
        tokens.contains("--text-muted: #5b6472"),
        "the light-theme --text-muted token is not #5b6472; #6b7280 is 4.16:1 on --bg-hover"
    );
    assert!(
        tokens.contains("--text-disabled: #7d8592"),
        "the light-theme --text-disabled token is missing"
    );

    let disabled = declarations_of_rule(&css, "button:disabled");
    assert!(
        !disabled.iter().any(|(prop, _)| prop == "opacity"),
        "button:disabled still carries an opacity; disabled labels should use --text-disabled: \
         {disabled:?}"
    );
    assert!(
        css.contains(".editor-actions {\n  flex-wrap: wrap;"),
        "`.editor-actions` no longer wraps; the action row would overlap the page header at a \
         narrow width (P3.18.1)"
    );
}

/// The body of the first brace-delimited block whose header contains `header`, with comments
/// already stripped. Brace counting is required here because `@media` and `@keyframes` wrap
/// nested rules; `declarations_of_rule`'s flat `split('}')` cannot delimit them.
fn brace_block<'a>(css: &'a str, header: &str) -> Option<&'a str> {
    let start = css.find(header)?;
    let open = css[start..].find('{')? + start;
    let mut depth = 0usize;
    for (i, ch) in css[open..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&css[open + 1..open + i]);
                }
            }
            _ => {}
        }
    }
    None
}

/// P3.18.8 D12: motion is limited to button hover/press feedback and custom menu entrances,
/// both instant when the system asks for reduced motion. Panel widths, page turns, tabs and
/// toasts must not animate.
///
/// Mutation pair (in `src/App.css`, the file this reads): delete the reduced-motion block or
/// its `animation: none` rule -> fails the reduced-motion assertions; remove the `.menu-panel`
/// `animation` declaration -> fails the menu assertion; add a second `@keyframes` -> fails the
/// single-keyframes assertion. Restored green after each.
#[test]
fn motion_is_limited_to_button_feedback_and_menu_entrances_and_honours_reduced_motion() {
    let css = strip_comments(&frontend_file("src/App.css"));

    let button = declarations_of_rule(&css, "button");
    let transition = declaration(&button, "transition")
        .unwrap_or_else(|| panic!("`button` has no transition: {button:?}"));
    assert!(
        transition.contains("background-color 120ms ease")
            && transition.contains("color 120ms ease"),
        "`button` transition is `{transition}`, not the 120ms background-color/color feedback"
    );

    let active = declarations_of_rule(&css, "button:active:not(:disabled)");
    let transform = declaration(&active, "transform")
        .unwrap_or_else(|| panic!("`button:active:not(:disabled)` has no transform: {active:?}"));
    assert!(
        transform.contains("scale(0.97)"),
        "`button:active:not(:disabled)` transform is `{transform}`, not the 0.97 press scale"
    );

    for (selector, origin) in [(".menu-panel", "top left"), (".tool-rail-menu", "left top")] {
        let rule = declarations_of_rule(&css, selector);
        let animation = declaration(&rule, "animation")
            .unwrap_or_else(|| panic!("`{selector}` has no entrance animation: {rule:?}"));
        assert!(
            animation.contains("menu-in 150ms cubic-bezier(0.23, 1, 0.32, 1)"),
            "`{selector}` animation is `{animation}`, not the 150ms menu entrance"
        );
        let origin_value = declaration(&rule, "transform-origin")
            .unwrap_or_else(|| panic!("`{selector}` has no transform-origin: {rule:?}"));
        assert_eq!(
            origin_value, origin,
            "`{selector}` scales from `{origin_value}`; it must grow from the trigger (`{origin}`)"
        );
    }

    let keyframes = brace_block(&css, "@keyframes menu-in")
        .unwrap_or_else(|| panic!("App.css has no `@keyframes menu-in`"));
    assert!(
        keyframes.contains("opacity: 0") && keyframes.contains("transform: scale(0.97)"),
        "`@keyframes menu-in` must start transparent and slightly small: {keyframes}"
    );
    assert_eq!(
        css.matches("@keyframes").count(),
        1,
        "only `menu-in` may be animated; panel widths, page turns, tabs and toasts are instant"
    );

    let reduced =
        brace_block(&css, "@media (prefers-reduced-motion: reduce)").unwrap_or_else(|| {
            panic!("App.css has no `@media (prefers-reduced-motion: reduce)` block")
        });
    let r_button = declarations_of_rule(reduced, "button");
    assert_eq!(
        declaration(&r_button, "transition"),
        Some("none"),
        "reduced motion must remove the button transition: {r_button:?}"
    );
    let r_active = declarations_of_rule(reduced, "button:active:not(:disabled)");
    assert_eq!(
        declaration(&r_active, "transform"),
        Some("none"),
        "reduced motion must remove the button press transform: {r_active:?}"
    );
    for selector in [".menu-panel", ".tool-rail-menu"] {
        let rule = declarations_of_rule(reduced, selector);
        assert_eq!(
            declaration(&rule, "animation"),
            Some("none"),
            "reduced motion must remove the `{selector}` entrance animation: {rule:?}"
        );
    }
}
