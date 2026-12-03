//! link-add.php and the shared edit-link-form.php.
use super::super::options::Request;
use super::super::page::{self, Admin, esc_attr, esc_html, esc_url, lossy, nonce, user_option};
use super::super::{dashboard, menu, misc, screens};
use super::{Ctx, Response, Result, Value, require_unhooked, value};
use std::fmt::Write as _;
use wprs_query::QueryContext as _;

const BOXES: &[(&str, &str, &str)] = &[
    ("linksubmitdiv", "Save", "side"),
    ("linkcategorydiv", "Categories", "normal"),
    ("linktargetdiv", "Target", "normal"),
    ("linkxfndiv", "Link Relationship (XFN)", "normal"),
    ("linkadvanceddiv", "Advanced", "normal"),
];

pub(super) fn add(ctx: &mut Ctx, pagenow: &'static str, query: &str) -> Result<Response> {
    let mut admin = match screens::bootstrap(ctx, pagenow, "")? {
        Ok(admin) => admin,
        Err(response) => return misc::link_denied(ctx, response),
    };
    if !admin.can(ctx, "manage_links")? {
        return screens::die(
            ctx,
            &admin,
            "Sorry, you are not allowed to add links to this site.",
            None,
            500,
        );
    }

    let request = Request::parse(ctx, query)?;
    let mut get = |name: &str, escape: fn(&mut Ctx, &[u8]) -> Result<String>| match request
        .get
        .get_bytes(name.as_bytes())
    {
        Some(Value::String(value)) => escape(ctx, value),
        _ => Ok(String::new()),
    };
    let link = Link {
        name: get("name", esc_attr)?,
        url: get("linkurl", esc_url)?,
        ..Link::default()
    };
    let form_id = request
        .request_value("link_id")
        .unwrap_or(Value::Null)
        .to_int()
        .saturating_abs();
    admin.screen.id = "link".into();
    admin.screen.base = "link".into();
    admin.screen_action = "add".into();
    admin.title = "Add Link".into();
    screen(ctx, &mut admin, &request, &link, form_id)
}

pub(super) fn edit(
    ctx: &mut Ctx,
    admin: &mut Admin,
    request: &Request,
    id: i64,
) -> Result<Response> {
    let prefix = ctx.table_prefix();
    let rows = ctx
        .query_rows(&format!(
            "SELECT * FROM {prefix}links WHERE link_id = {id} LIMIT 1"
        ))
        .map_err(|e| e.to_string())?;
    let Some(row) = rows.first() else {
        return screens::die(ctx, admin, "Link not found.", None, 500);
    };
    let field = |name: &str| super::manager::field(row, name);
    let mut attr = |name: &str| {
        require_unhooked(ctx, &format!("edit_{name}"))?;
        esc_attr(ctx, field(name))
    };
    let mut link = Link {
        id,
        name: attr("link_name")?,
        url: attr("link_url")?,
        description: attr("link_description")?,
        rel: attr("link_rel")?,
        image: attr("link_image")?,
        rss: attr("link_rss")?,
        ..Link::default()
    };
    for key in [
        "link_id",
        "link_owner",
        "link_updated",
        "link_notes",
        "link_target",
        "link_visible",
        "link_rating",
    ] {
        require_unhooked(ctx, &format!("edit_{key}"))?;
    }
    link.notes = esc_html(ctx, field("link_notes"))?;
    link.target = Some(match field("link_target") {
        b"_blank" => "_blank",
        b"_top" => "_top",
        _ => "",
    });
    let visible = field("link_visible")
        .iter()
        .copied()
        .filter(|byte| matches!(byte, b'Y' | b'N' | b'y' | b'n'))
        .collect::<Vec<_>>();
    link.private = visible == b"N";
    link.rating = Some(super::manager::id(row, "link_rating"));

    admin.title = "Edit Link".into();
    admin.submenu_file = Some("link-manager.php".into());
    screen(ctx, admin, request, &link, id)
}

#[derive(Default)]
struct Link {
    id: i64,
    name: String,
    url: String,
    description: String,
    rel: String,
    image: String,
    rss: String,
    notes: String,
    target: Option<&'static str>,
    private: bool,
    rating: Option<i64>,
}

/// Fires the 4 hooks of `wp-admin/edit-link-form.php`:
/// `add_meta_boxes`, `add_meta_boxes_link`, `do_meta_boxes` (`normal`,
/// `advanced`, `side`), and `submitlink_box`.
pub(crate) fn fire_edit_link_form_hooks(ctx: &mut Ctx, link: &Value) {
    let link_type = Value::String(b"link".to_vec());
    wprs_hooks::do_action_ref_array(ctx, "add_meta_boxes", &[link_type.clone(), link.clone()]);
    wprs_hooks::do_action_ref_array(ctx, "add_meta_boxes_link", std::slice::from_ref(link));
    for context in ["normal", "advanced", "side"] {
        wprs_hooks::do_action_ref_array(
            ctx,
            "do_meta_boxes",
            &[
                link_type.clone(),
                Value::String(context.as_bytes().to_vec()),
                link.clone(),
            ],
        );
    }
    wprs_hooks::do_action_ref_array(ctx, "submitlink_box", &[]);
}

fn link_to_value(link: &Link) -> Value {
    let mut props = wprs_php::PhpArray::new();
    let mut ins = |k: &str, v: Value| {
        props.insert(wprs_php::Key::from_bytes(k.as_bytes().to_vec()), v);
    };
    ins("link_id", Value::Int(link.id));
    ins("link_name", Value::String(link.name.as_bytes().to_vec()));
    ins("link_url", Value::String(link.url.as_bytes().to_vec()));
    ins(
        "link_description",
        Value::String(link.description.as_bytes().to_vec()),
    );
    ins("link_rel", Value::String(link.rel.as_bytes().to_vec()));
    ins("link_image", Value::String(link.image.as_bytes().to_vec()));
    ins("link_rss", Value::String(link.rss.as_bytes().to_vec()));
    ins("link_notes", Value::String(link.notes.as_bytes().to_vec()));
    ins(
        "link_target",
        Value::String(link.target.unwrap_or("").as_bytes().to_vec()),
    );
    ins(
        "link_visible",
        Value::String(if link.private {
            b"N".to_vec()
        } else {
            b"Y".to_vec()
        }),
    );
    ins("link_rating", Value::Int(link.rating.unwrap_or(0)));
    Value::Object {
        class: "stdClass".to_string(),
        properties: props,
    }
}

fn screen(
    ctx: &mut Ctx,
    admin: &mut Admin,
    request: &Request,
    link: &Link,
    form_id: i64,
) -> Result<Response> {
    for hook in [
        "screen_layout_columns",
        "hidden_meta_boxes",
        "default_hidden_meta_boxes",
        "post_submitbox_start",
        "wp_is_mobile",
        "the_category",
        "get_terms",
        "get_object_terms",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let link_val = link_to_value(link);
    let link_type = Value::String(b"link".to_vec());
    wprs_hooks::do_action_ref_array(
        ctx,
        "add_meta_boxes",
        &[link_type.clone(), link_val.clone()],
    );
    wprs_hooks::do_action_ref_array(ctx, "add_meta_boxes_link", std::slice::from_ref(&link_val));
    for context in ["normal", "advanced", "side"] {
        wprs_hooks::do_action_ref_array(
            ctx,
            "do_meta_boxes",
            &[
                link_type.clone(),
                Value::String(context.as_bytes().to_vec()),
                link_val.clone(),
            ],
        );
    }
    admin.parent_file = "link-manager.php".into();
    admin.enqueue_script("link")?;
    admin.enqueue_script("xfn")?;
    if wprs_theme::ThemeContext::theme_state(ctx).mobile {
        admin.enqueue_script("jquery-touch-punch")?;
    }
    admin.screen.add_help((
        "overview".into(), "Overview".into(),
        concat!(
            "<p>You can add or edit links on this screen by entering information in each of the boxes. Only the link&#8217;s web address and name (the text you want to display on your site as the link) are required fields.</p>",
            "<p>The boxes for link name, web address, and description have fixed positions, while the others may be repositioned using drag and drop. You can also hide boxes you do not use in the Screen Options tab, or minimize boxes by clicking on the title bar of the box.</p>",
            "<p>XFN stands for <a href=\"https://gmpg.org/xfn/\">XHTML Friends Network</a>, which is optional. WordPress allows the generation of XFN attributes to show how you are related to the authors/owners of the site to which you are linking.</p>",
        ).into(),
    ));
    admin.screen.set_help_sidebar(concat!(
        "<p><strong>For more information:</strong></p>",
        "<p><a href=\"https://codex.wordpress.org/Links_Add_New_Screen\">Documentation on Creating Links</a></p>",
        "<p><a href=\"https://wordpress.org/support/forums/\">Support forums</a></p>",
    ).into());

    let uid = admin.user_id;
    let columns = user_option(ctx, uid, "screen_layout_link")?.to_int();
    let columns = if columns == 0 { 2 } else { columns };
    let hidden = user_option(ctx, uid, "metaboxhidden_link")?;
    let closed = user_option(ctx, uid, "closedpostboxes_link")?;
    let sorted = user_option(ctx, uid, "meta-box-order_link")?;
    admin.screen.options = Some(screen_options(&hidden, columns));

    let menu = menu::output(ctx, admin)?;
    let mut body = page::header(ctx, admin, &menu)?;
    let mut out = format!(
        "<div class=\"wrap\">\n<h1 class=\"wp-heading-inline\">\n{}</h1>\n\n<a href=\"link-add.php\" class=\"page-title-action\">Add Link</a>\n\n<hr class=\"wp-header-end\">\n\n",
        admin.title,
    );
    if request.get.get_bytes(b"added").is_some() {
        out.push_str(
            "<div id=\"message\" class=\"notice is-dismissible updated\"><p>Link added.</p></div>",
        );
    }
    let (name, action) = if form_id == 0 {
        ("addlink", "add-bookmark".into())
    } else {
        ("editlink", format!("update-bookmark_{form_id}"))
    };
    let uri = ctx.request_uri.clone();
    let referer = super::super::terms::remove_args(ctx, &["_wp_http_referer"], &uri)?;
    let referer = esc_url(ctx, &referer)?;
    writeln!(
        out,
        "<form name=\"{name}\" id=\"{name}\" method=\"post\" action=\"link.php\">"
    )
    .unwrap();
    for (action, name) in [
        (action.as_str(), "_wpnonce"),
        ("closedpostboxes", "closedpostboxesnonce"),
        ("meta-box-order", "meta-box-order-nonce"),
    ] {
        let token = nonce(ctx, action)?;
        write!(
            out,
            "<input type=\"hidden\" id=\"{name}\" name=\"{name}\" value=\"{token}\" />"
        )
        .unwrap();
        if name == "_wpnonce" {
            write!(
                out,
                "<input type=\"hidden\" name=\"_wp_http_referer\" value=\"{referer}\" />"
            )
            .unwrap();
        }
    }
    let columns = if columns == 1 { 1 } else { 2 };
    write!(out, "\n<div id=\"poststuff\">\n\n<div id=\"post-body\" class=\"metabox-holder columns-{columns}\">\n<div id=\"post-body-content\">\n").unwrap();
    let url = esc_url(ctx, link.url.as_bytes())?;
    let name = esc_attr(ctx, link.name.as_bytes())?;
    let desc = esc_attr(ctx, link.description.as_bytes())?;
    for (id, field, label, val, class, help) in [
        (
            "namediv",
            "link_name",
            "Name",
            name,
            "",
            "Example: Nifty blogging software",
        ),
        (
            "addressdiv",
            "link_url",
            "Web Address",
            url,
            " class=\"code\"",
            "Example: <code>https://wordpress.org/</code> &#8212; do not forget the <code>https://</code>",
        ),
        (
            "descriptiondiv",
            "link_description",
            "Description",
            desc,
            "",
            "This will be shown when someone hovers over the link in the blogroll, or optionally below the link.",
        ),
    ] {
        write!(out, "<div id=\"{id}\" class=\"postbox\">\n<h2 class=\"postbox-header\"><label for=\"{field}\">{label}</label></h2>\n<div class=\"inside\">\n\t<input type=\"text\" name=\"{field}\" size=\"30\" maxlength=\"255\"{class} value=\"{val}\" id=\"{field}\" />\n\t<p>{help}</p>\n</div>\n</div>\n").unwrap();
    }
    out.push_str("</div><!-- /post-body-content -->\n\n<div id=\"postbox-container-1\" class=\"postbox-container\">\n");
    wprs_hooks::do_action_ref_array(ctx, "submitlink_box", &[]);
    let mut boxes: Vec<_> = BOXES.iter().copied().map(Some).collect();
    let mut reordered = Vec::new();
    if let Value::Array(sorted) = sorted {
        for (group, ids) in sorted.iter() {
            let wprs_php::Key::String(group) = group else {
                continue;
            };
            let Value::String(ids) = ids else { continue };
            for id in ids.split(|&byte| byte == b',') {
                if let Some(slot) = boxes
                    .iter_mut()
                    .find(|slot| slot.is_some_and(|b| b.0.as_bytes() == id))
                {
                    let (id, title, _) = slot.take().unwrap();
                    reordered.push((id, title, lossy(group)));
                }
            }
        }
    }
    let boxes = reordered
        .iter()
        .map(|(id, title, group)| (*id, *title, group.as_str()))
        .chain(boxes.into_iter().flatten())
        .collect::<Vec<_>>();
    for group in ["side", "normal", "advanced"] {
        write!(
            out,
            "<div id=\"{group}-sortables\" class=\"meta-box-sortables\">"
        )
        .unwrap();
        for (id, title, _) in boxes.iter().copied().filter(|b| b.2 == group) {
            require_unhooked(ctx, &format!("postbox_classes_link_{id}"))?;
            let content = match id {
                "linksubmitdiv" => submit(ctx, request, link)?,
                "linkcategorydiv" => categories(ctx, link.id)?,
                "linktargetdiv" => target(link),
                "linkxfndiv" => xfn(link),
                "linkadvanceddiv" => advanced(link),
                _ => unreachable!(),
            };
            out.push_str(&dashboard::postbox_markup(
                id,
                title,
                contains(&hidden, id),
                contains(&closed, id),
                &content,
            ));
        }
        out.push_str("</div>");
        if group == "side" {
            out.push_str("</div>\n<div id=\"postbox-container-2\" class=\"postbox-container\">\n");
        }
    }
    out.push_str("</div>\n");
    if form_id != 0 {
        let cat_id = request
            .request_value("cat_id")
            .unwrap_or(Value::Null)
            .to_int()
            .saturating_abs();
        write!(out, "<input type=\"hidden\" name=\"action\" value=\"save\" />\n<input type=\"hidden\" name=\"link_id\" value=\"{form_id}\" />\n<input type=\"hidden\" name=\"cat_id\" value=\"{cat_id}\" />\n").unwrap();
    } else {
        out.push_str("<input type=\"hidden\" name=\"action\" value=\"add\" />\n");
    }
    out.push_str("\n</div>\n</div>\n\n</form>\n</div>\n");
    body.extend(out.into_bytes());
    body.extend(page::footer(ctx, admin)?);
    Ok(Response {
        status: 200,
        headers: page::response_headers(ctx, admin)?,
        body,
    })
}

fn contains(value: &Value, id: &str) -> bool {
    matches!(value, Value::Array(items) if items.iter().any(|(_, value)| {
        matches!(value, Value::String(s) if s == id.as_bytes())
    }))
}

fn screen_options(hidden: &Value, columns: i64) -> String {
    let mut out = String::from(
        "\t\t<fieldset class=\"metabox-prefs\">\n\t\t<legend>Screen elements</legend>\n\t\t<p>\n\t\t\tSome screen elements can be shown or hidden by using the checkboxes.\t\t\tExpand or collapse the elements by clicking on their headings, and arrange them by dragging their headings or by clicking on the up and down arrows.\t\t</p>\n\t\t<div class=\"metabox-prefs-container\">\n\t\t",
    );
    for &(id, title, _) in &BOXES[1..] {
        let checked = if contains(hidden, id) {
            ""
        } else {
            " checked='checked'"
        };
        write!(out, "<label for=\"{id}-hide\"><input class=\"hide-postbox-tog\" name=\"{id}-hide\" type=\"checkbox\" id=\"{id}-hide\" value=\"{id}\" {checked} />{title}</label>").unwrap();
    }
    out.push_str("\t\t</div>\n\t\t</fieldset>\n\t\t\t\t<fieldset class='columns-prefs'>\n\t\t<legend class=\"screen-layout\">Layout</legend>\n");
    for (column, label) in [(1, "1 column"), (2, "2 columns")] {
        let checked = if column == columns {
            " checked='checked'"
        } else {
            ""
        };
        write!(out, "\t\t\t\t\t<label class=\"columns-prefs-{column}\">\n\t\t\t<input type='radio' name='screen_columns' value='{column}' {checked} />\n\t\t\t{label}\t\t\t</label>\n").unwrap();
    }
    out.push_str("\t\t\t\t</fieldset>\n\t\t");
    out
}

fn submit(ctx: &mut Ctx, request: &Request, link: &Link) -> Result<String> {
    let mut out = String::from(
        "
<div class=\"submitbox\" id=\"submitlink\">
<div id=\"minor-publishing\">
<div style=\"display:none;\">
	<input type=\"submit\" name=\"save\" id=\"save\" class=\"button\" value=\"Save\" /></div>
<div id=\"minor-publishing-actions\">
<div id=\"preview-action\">
	",
    );
    if link.id != 0 {
        writeln!(
            out,
            "<a class=\"preview button\" href=\"{}\" target=\"_blank\">Visit Link</a>",
            link.url
        )
        .unwrap();
    }
    out.push_str("</div>\n<div class=\"clear\"></div>\n</div>\n\n<div id=\"misc-publishing-actions\">\n<div class=\"misc-pub-section misc-pub-private\">\n\t");
    let checked = if link.private {
        " checked='checked'"
    } else {
        ""
    };
    write!(out, "<label for=\"link_private\" class=\"selectit\"><input id=\"link_private\" name=\"link_visible\" type=\"checkbox\" value=\"N\" {checked} /> Keep this link private</label>\n</div>\n</div>\n\n</div>\n\n<div id=\"major-publishing-actions\">\n\t<div id=\"delete-action\">\n\t").unwrap();
    if matches!(value(&request.get, "action"), Value::String(s) if s == b"edit") {
        let id = link.id;
        let token = nonce(ctx, &format!("delete-bookmark_{id}"))?;
        let question = super::manager::confirm_delete(ctx, &link.name)?;
        write!(out, "<a class=\"submitdelete deletion\" href=\"link.php?action=delete&amp;link_id={id}&amp;_wpnonce={token}\" onclick=\"return confirm( '{question}' );\">Delete</a>\t").unwrap();
    }
    let label = if link.id == 0 {
        "Add Link"
    } else {
        "Update Link"
    };
    write!(out, "</div>\n\n<div id=\"publishing-action\">\n\t<input name=\"save\" type=\"submit\" class=\"button button-primary button-large\" id=\"publish\" value=\"{label}\" />\n</div>\n<div class=\"clear\"></div>\n</div>\n\t<div class=\"clear\"></div>\n</div>\n\t").unwrap();
    Ok(out)
}

fn categories(ctx: &mut Ctx, id: i64) -> Result<String> {
    let prefix = ctx.table_prefix();
    let mut selected = if id == 0 {
        Vec::new()
    } else {
        ctx.query_column(&format!(
            "SELECT tt.term_id FROM {prefix}term_taxonomy tt JOIN {prefix}term_relationships tr ON tr.term_taxonomy_id = tt.term_taxonomy_id WHERE tt.taxonomy = 'link_category' AND tr.object_id = {id}"
        )).map_err(|e| e.to_string())?
    };
    if selected.is_empty() {
        selected.push(b"1".to_vec());
    }
    let query = format!(
        "SELECT t.term_id, t.name FROM {prefix}terms t JOIN {prefix}term_taxonomy tt ON t.term_id = tt.term_id WHERE tt.taxonomy = 'link_category'"
    );
    let all = ctx
        .query_rows(&format!("{query} ORDER BY t.name ASC"))
        .map_err(|e| e.to_string())?;
    let popular = ctx
        .query_rows(&format!(
            "{query} AND tt.count > 0 ORDER BY tt.count DESC LIMIT 10"
        ))
        .map_err(|e| e.to_string())?;
    let mut out = String::from(
        r##"
<div id="taxonomy-linkcategory" class="categorydiv">
	<ul id="category-tabs" class="category-tabs" role="tablist">
		<li class="tabs"><a href="#categories-all" role="tab" aria-controls="categories-all" aria-selected="true">All categories</a></li>
		<li class="hide-if-no-js"><a href="#categories-pop" role="tab" aria-controls="categories-pop">Most Used</a></li>
	</ul>

	<div id="categories-all" class="tabs-panel" role="tabpanel">
		<ul id="categorychecklist" data-wp-lists="list:category" class="categorychecklist form-no-clear">
			"##,
    );
    for row in &all {
        let raw_id = super::manager::field(row, "term_id");
        let id = lossy(raw_id);
        let name = esc_html(ctx, super::manager::field(row, "name"))?;
        let checked = if selected.iter().any(|value| value == raw_id) {
            " checked=\"checked\""
        } else {
            ""
        };
        write!(out, "<li id=\"link-category-{id}\"><label for=\"in-link-category-{id}\" class=\"selectit\"><input value=\"{id}\" type=\"checkbox\" name=\"link_category[]\" id=\"in-link-category-{id}\"{checked}/> {name}</label></li>").unwrap();
    }
    out.push_str(
        r#"		</ul>
	</div>

	<div id="categories-pop" class="tabs-panel" style="display: none;" role="tabpanel">
		<ul id="categorychecklist-pop" class="categorychecklist form-no-clear">
			"#,
    );
    for row in &popular {
        let term_id = super::manager::id(row, "term_id");
        let name = esc_html(ctx, super::manager::field(row, "name"))?;
        write!(out, "\n\t\t<li id=\"popular-link_category-{term_id}\" class=\"popular-category\">\n\t\t\t<label class=\"selectit\">\n\t\t\t\t<input id=\"in-popular-link_category-{term_id}\" type=\"checkbox\"  value=\"{term_id}\"  />\n\t\t\t\t{name}\t\t\t</label>\n\t\t</li>\n\n\t\t").unwrap();
    }
    out.push_str(r##"		</ul>
	</div>

	<div id="category-adder" class="wp-hidden-children">
		<a id="category-add-toggle" href="#category-add" class="taxonomy-add-new">+ Add Category</a>
		<p id="link-category-add" class="wp-hidden-child">
			<label class="screen-reader-text" for="newcat">
				+ Add Category			</label>
			<input type="text" name="newcat" id="newcat" class="form-required form-input-tip" value="New category name" aria-required="true" />
			<input type="button" id="link-category-add-submit" data-wp-lists="add:categorychecklist:link-category-add" class="button" value="Add" />
			"##);
    let token = nonce(ctx, "add-link-category")?;
    write!(out, "<input type=\"hidden\" id=\"_ajax_nonce\" name=\"_ajax_nonce\" value=\"{token}\" />\t\t\t<span id=\"category-ajax-response\"></span>\n\t\t</p>\n\t</div>\n</div>\n\t").unwrap();
    Ok(out)
}

fn target(link: &Link) -> String {
    let mut out = String::from(
        "\n<fieldset><legend class=\"screen-reader-text\"><span>Target</span></legend>\n",
    );
    for (suffix, target, name, description) in [
        ("blank", "_blank", "_blank", "new window or tab."),
        (
            "top",
            "_top",
            "_top",
            "current window or tab, with no frames.",
        ),
        ("none", "", "_none", "same window or tab."),
    ] {
        let checked = if link.target == Some(target) {
            "checked=\"checked\""
        } else {
            ""
        };
        write!(out, "<p><label for=\"link_target_{suffix}\" class=\"selectit\">\n<input id=\"link_target_{suffix}\" type=\"radio\" name=\"link_target\" value=\"{target}\" {checked} />\n\t<code>{name}</code> &mdash; {description}</label></p>\n").unwrap();
    }
    out.push_str("</fieldset>\n<p>Choose the target frame for your link.</p>\n\t");
    out
}

fn xfn(link: &Link) -> String {
    let mut out = format!(
        r#"
<table class="links-table">
	<tr>
		<th scope="row"><label for="link_rel">rel:</label></th>
		<td><input type="text" name="link_rel" id="link_rel" value="{}" /></td>
	</tr>
	<tr>
		<th scope="row">identity</th>
		<td><fieldset>
			<legend class="screen-reader-text"><span>identity</span></legend>
			<label for="me">
			<input type="checkbox" name="identity" value="me" id="me" {} />
			another web address of mine</label>
		</fieldset></td>
	</tr>
"#,
        link.rel,
        if link.rel.split_ascii_whitespace().any(|rel| rel == "me") {
            " checked=\"checked\""
        } else {
            ""
        }
    );
    for (group, kind, values) in [
        (
            "friendship",
            "radio",
            &["contact", "acquaintance", "friend", ""][..],
        ),
        ("physical", "checkbox", &["met"][..]),
        ("professional", "checkbox", &["co-worker", "colleague"][..]),
        (
            "geographical",
            "radio",
            &["co-resident", "neighbor", ""][..],
        ),
        (
            "family",
            "radio",
            &["child", "kin", "parent", "sibling", "spouse", ""][..],
        ),
        (
            "romantic",
            "checkbox",
            &["muse", "crush", "date", "sweetheart"][..],
        ),
    ] {
        let title = match group {
            "physical" => " physical ",
            "professional" => " professional ",
            _ => group,
        };
        write!(out, "\t<tr>\n\t\t<th scope=\"row\">{title}</th>\n\t\t<td><fieldset>\n\t\t\t<legend class=\"screen-reader-text\"><span>{group}</span></legend>\n").unwrap();
        for &val in values {
            let (id, label) = match val {
                "" => (group, "none"),
                "sweetheart" => (group, val),
                _ => (val, val),
            };
            let checked = if val.is_empty() {
                !link
                    .rel
                    .split_ascii_whitespace()
                    .any(|rel| values.contains(&rel))
            } else {
                link.rel.split_ascii_whitespace().any(|rel| rel == val)
            };
            let checked = if checked { " checked=\"checked\"" } else { "" };
            write!(out, "\t\t\t<label for=\"{id}\">\n\t\t\t<input class=\"valinp\" type=\"{kind}\" name=\"{group}\" value=\"{val}\" id=\"{id}\" {checked} />&nbsp;{label}\n\t\t\t</label>\n").unwrap();
        }
        out.push_str("\t\t</fieldset></td>\n\t</tr>\n");
    }
    out.push_str("\n</table>\n<p>If the link is to a person, you can specify your relationship with them using the above form. If you would like to learn more about the idea check out <a href=\"https://gmpg.org/xfn/\">XFN</a>.</p>\n\t");
    out
}

fn advanced(link: &Link) -> String {
    let mut out = format!(
        r#"
<table class="links-table" cellpadding="0">
	<tr>
		<th scope="row"><label for="link_image">Image Address</label></th>
		<td><input type="text" name="link_image" class="code" id="link_image" maxlength="255" value="{}" /></td>
	</tr>
	<tr>
		<th scope="row"><label for="rss_uri">RSS Address</label></th>
		<td><input name="link_rss" class="code" type="text" id="rss_uri" maxlength="255" value="{}" /></td>
	</tr>
	<tr>
		<th scope="row">
			<label for="link_notes">
				Notes			</label>
		</th>
		<td><textarea name="link_notes" id="link_notes" rows="10">{}</textarea></td>
	</tr>
	<tr>
		<th scope="row"><label for="link_rating">Rating</label></th>
		<td><select name="link_rating" id="link_rating" size="1">
		"#,
        link.image, link.rss, link.notes
    );
    for rating in 0..=10 {
        let selected = if link.rating == Some(rating) {
            " selected=\"selected\""
        } else {
            ""
        };
        write!(
            out,
            "<option value=\"{rating}\"{selected}>{rating}</option>"
        )
        .unwrap();
    }
    out.push_str(
        "\t\t</select>&nbsp;(Leave at 0 for no rating.)\n\t\t</td>\n\t</tr>\n</table>\n\t",
    );
    out
}
