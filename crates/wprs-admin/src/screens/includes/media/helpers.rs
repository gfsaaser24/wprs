//! Small HTML helpers from pinned `wp-admin/includes/media.php`.

use super::{Result, page};
use crate::{Ctx, login};
use wprs_php::{Key, PhpArray, Value};

/// `media_upload_text_after()`.
pub(crate) fn media_upload_text_after() -> Vec<u8> {
    Vec::new()
}

/// `media_upload_html_bypass()` (echoed output).
pub(crate) fn media_upload_html_bypass() -> Vec<u8> {
    b"\t<p class=\"upload-html-bypass hide-if-no-js\">\n\tYou are using the browser&#8217;s built-in file uploader. The WordPress uploader includes multiple file selection and drag and drop capability. <button type=\"button\" class=\"button-link\">Switch to the multi-file uploader</button>.\t</p>\n\t".to_vec()
}

/// `media_upload_flash_bypass()` (echoed output).
pub(crate) fn media_upload_flash_bypass() -> Vec<u8> {
    b"\t<p class=\"upload-flash-bypass\">\n\tYou are using the multi-file uploader. Problems? Try the <button type=\"button\" class=\"button-link\">browser uploader</button> instead.\t</p>\n\t".to_vec()
}

/// `wp_caption_input_textarea( $edit_post )`.
pub(crate) fn wp_caption_input_textarea(post_id: i64, post_excerpt: &[u8]) -> Vec<u8> {
    let name = format!("attachments[{post_id}][post_excerpt]");
    let mut out = format!("<textarea name=\"{name}\" id=\"{name}\">").into_bytes();
    out.extend_from_slice(post_excerpt);
    out.extend_from_slice(b"</textarea>");
    out
}

/// `image_align_input_fields( $post, $checked )`; `user_align` is the `align` user setting
/// (`get_user_setting( 'align', 'none' )`) used when `$checked` is empty.
pub(crate) fn image_align_input_fields(post_id: i64, checked: &Value, user_align: &str) -> Vec<u8> {
    let user_align = Value::String(user_align.as_bytes().to_vec());
    let checked = if checked.to_bool() {
        checked
    } else {
        &user_align
    };
    let alignments = [
        ("none", "None"),
        ("left", "Left"),
        ("center", "Center"),
        ("right", "Right"),
    ];
    let wanted = checked.to_string_bytes();
    let checked = if alignments
        .iter()
        .any(|(n, _)| n.as_bytes() == wanted.as_slice())
    {
        String::from_utf8_lossy(&wanted).into_owned()
    } else {
        "none".to_owned()
    };
    let output: Vec<String> = alignments
        .iter()
        .map(|(name, label)| {
            format!(
                "<input type='radio' name='attachments[{post_id}][align]' id='image-align-{name}-{post_id}' value='{name}'{} /><label for='image-align-{name}-{post_id}' class='align image-align-{name}-label'>{label}</label>",
                if checked == *name { " checked='checked'" } else { "" }
            )
        })
        .collect();
    output.join("\n").into_bytes()
}

/// `get_upload_iframe_src( $type, $post_id, $tab )`; `global_post_id` is `$post_ID`.
pub(crate) fn get_upload_iframe_src(
    ctx: &mut Ctx,
    kind: &Value,
    post_id: &Value,
    tab: &Value,
    global_post_id: i64,
) -> Result<Vec<u8>> {
    let post_id = if post_id.to_bool() {
        post_id.to_int()
    } else {
        global_post_id
    };
    let admin = login::admin_url(ctx, "media-upload.php", "admin")?;
    let mut src = login::add_query_arg(ctx, &[("post_id", Value::Int(post_id))], &admin)?;
    if kind.to_bool() && !matches!(kind, Value::String(s) if s == b"media") {
        src = login::add_query_arg(ctx, &[("type", kind.clone())], &src)?;
    }
    if tab.to_bool() {
        src = login::add_query_arg(ctx, &[("tab", tab.clone())], &src)?;
    }
    let mut hook = kind.to_string_bytes();
    hook.extend_from_slice(b"_upload_iframe_src");
    let filtered = wprs_hooks::apply_filters(
        ctx,
        &String::from_utf8_lossy(&hook),
        Value::String(src),
        &[],
    )
    .to_string_bytes();
    login::add_query_arg(ctx, &[("TB_iframe", Value::Bool(true))], &filtered)
}

/// `image_size_input_fields( $post, $check )`; `user_imgsize` is `get_user_setting( 'imgsize', 'medium' )`.
pub(crate) fn image_size_input_fields(
    ctx: &mut Ctx,
    post_id: i64,
    check: &Value,
    user_imgsize: &[u8],
) -> Result<Value> {
    let mut defaults = PhpArray::new();
    for (name, label) in [
        ("thumbnail", "Thumbnail"),
        ("medium", "Medium"),
        ("large", "Large"),
        ("full", "Full Size"),
    ] {
        defaults.insert(
            Key::from_bytes(name.as_bytes().to_vec()),
            Value::String(label.as_bytes().to_vec()),
        );
    }
    let names =
        wprs_hooks::apply_filters(ctx, "image_size_names_choose", Value::Array(defaults), &[]);
    let mut check = if check.to_bool() {
        check.clone()
    } else {
        Value::String(user_imgsize.to_vec())
    };
    let Value::Array(names) = names else {
        return Err("image_size_names_choose filter result that is not an array".to_owned());
    };
    let mut output: Vec<Vec<u8>> = Vec::new();
    for (key, label) in names.iter() {
        let size_value = match key {
            Key::Int(i) => Value::Int(*i),
            Key::String(s) => Value::String(s.clone()),
        };
        let size = size_value.to_string_bytes();
        let downsize = wprs_theme::attachment::image_downsize_info(ctx, post_id, &size)
            .map_err(|e| format!("{e:?}"))?;
        let mut checked = "";
        let enabled = downsize.as_ref().is_some_and(|d| d.3) || size == b"full";
        let css_id = format!("image-size-{}-{post_id}", String::from_utf8_lossy(&size));
        if size_value == check {
            if enabled {
                checked = " checked='checked'";
            } else {
                check = Value::String(Vec::new());
            }
        } else if !check.to_bool() && enabled && size != b"thumbnail" {
            check = size_value.clone();
            checked = " checked='checked'";
        }
        let size_text = String::from_utf8_lossy(&size).into_owned();
        let mut html = format!(
            "<div class='image-size-item'><input type='radio' {}name='attachments[{post_id}][image-size]' id='{css_id}' value='{size_text}'{checked} />",
            if enabled { "" } else { " disabled='disabled'" }
        )
        .into_bytes();
        html.extend_from_slice(format!("<label for='{css_id}'>").as_bytes());
        html.extend_from_slice(&label.to_string_bytes());
        html.extend_from_slice(b"</label>");
        if enabled {
            let (w, h) = downsize.as_ref().map_or((0, 0), |d| (d.1, d.2));
            html.extend_from_slice(
                format!(" <label for='{css_id}' class='help'>({w}&nbsp;&times;&nbsp;{h})</label>")
                    .as_bytes(),
            );
        }
        html.extend_from_slice(b"</div>");
        output.push(html);
    }
    let mut out = PhpArray::new();
    out.insert(
        Key::from_bytes(b"label".to_vec()),
        Value::String(b"Size".to_vec()),
    );
    out.insert(
        Key::from_bytes(b"input".to_vec()),
        Value::String(b"html".to_vec()),
    );
    out.insert(
        Key::from_bytes(b"html".to_vec()),
        Value::String(output.join(&b'\n')),
    );
    Ok(Value::Array(out))
}

/// `image_link_input_fields( $post, $url_type )`; `user_urlbutton` is `get_user_setting( 'urlbutton', 'post' )`.
pub(crate) fn image_link_input_fields(
    ctx: &mut Ctx,
    post_id: i64,
    url_type: &Value,
    user_urlbutton: &[u8],
) -> Result<Vec<u8>> {
    let file = wprs_theme::attachment::wp_get_attachment_url(ctx, post_id)
        .map_err(|e| format!("{e:?}"))?
        .unwrap_or_default();
    let post = wprs_theme::comments::get_post(ctx, post_id)
        .map_err(|e| format!("{e:?}"))?
        .ok_or_else(|| "get_attachment_link for a missing post".to_owned())?;
    let link =
        wprs_feeds::permalinks::get_attachment_link(ctx, &post).map_err(|e| e.to_string())?;
    let url_type = if url_type.to_bool() {
        url_type.to_string_bytes()
    } else {
        user_urlbutton.to_vec()
    };
    let url: &[u8] = match url_type.as_slice() {
        b"file" => &file,
        b"post" => &link,
        _ => b"",
    };
    let mut out = format!(
        "\n\t<input type='text' class='text urlfield' name='attachments[{post_id}][url]' value='{}' /><br />\n\t<button type='button' class='button urlnone' data-link-url=''>None</button>\n\t<button type='button' class='button urlfile' data-link-url='{}'>File URL</button>\n\t<button type='button' class='button urlpost' data-link-url='{}'>Attachment Post URL</button>\n",
        page::esc_attr(ctx, url)?,
        page::esc_url(ctx, &file)?,
        page::esc_url(ctx, &link)?,
    )
    .into_bytes();
    out.shrink_to_fit();
    Ok(out)
}

/// `image_attachment_fields_to_edit( $form_fields, $post )`.
pub(crate) fn image_attachment_fields_to_edit(form_fields: Value) -> Value {
    form_fields
}

/// `media_single_attachment_fields_to_edit( $form_fields, $post )`.
pub(crate) fn media_single_attachment_fields_to_edit(form_fields: Value) -> Value {
    unset_keys(form_fields, &[b"url", b"align", b"image-size"])
}

/// `media_post_single_attachment_fields_to_edit( $form_fields, $post )`.
pub(crate) fn media_post_single_attachment_fields_to_edit(form_fields: Value) -> Value {
    unset_keys(form_fields, &[b"image_url"])
}

fn unset_keys(form_fields: Value, keys: &[&[u8]]) -> Value {
    match form_fields {
        Value::Array(mut array) => {
            for key in keys {
                array.remove(&Key::from_bytes(key.to_vec()));
            }
            Value::Array(array)
        }
        other => other,
    }
}

/// `media_upload_max_image_resize()` (echoed output); `upload_resize` is `get_user_setting( 'upload_resize' )`
/// and `can_manage_options` is `current_user_can( 'manage_options' )`.
pub(crate) fn media_upload_max_image_resize(
    ctx: &mut Ctx,
    upload_resize: bool,
    can_manage_options: bool,
) -> Result<Vec<u8>> {
    let checked = if upload_resize {
        " checked=\"true\""
    } else {
        ""
    };
    let (a, end) = if can_manage_options {
        let url = login::admin_url(ctx, "options-media.php", "admin")?;
        (
            format!(
                "<a href=\"{}\" target=\"_blank\">",
                page::esc_url(ctx, &url)?
            ),
            "</a>",
        )
    } else {
        (String::new(), "")
    };
    let size = |ctx: &mut Ctx, name: &str| -> Result<i64> {
        wprs_options::get(ctx, name, Some(Value::String(b"1024".to_vec())))
            .map(|v| v.to_int())
            .map_err(|e| e.to_string())
    };
    let width = size(ctx, "large_size_w")?;
    let height = size(ctx, "large_size_h")?;
    Ok(format!(
        "\t<p class=\"hide-if-no-js\"><label>\n\t<input name=\"image_resize\" type=\"checkbox\" id=\"image_resize\" value=\"true\"{checked} />\n\tScale images to match the large size selected in {a}image options{end} ({width} &times; {height}).\t</label></p>\n\t"
    )
    .into_bytes())
}

/// `wp_media_insert_url_form( $default_view )`; `default_align` is `get_option( 'image_default_align' )`.
pub(crate) fn wp_media_insert_url_form(
    ctx: &mut Ctx,
    default_view: &[u8],
    default_align: &Value,
) -> Vec<u8> {
    let caption_enabled =
        !wprs_hooks::apply_filters(ctx, "disable_captions", Value::String(Vec::new()), &[])
            .to_bool();
    let default_align = if default_align.to_bool() {
        default_align.to_string_bytes()
    } else {
        b"none".to_vec()
    };
    let (view, table_class): (&str, &str) = if default_view == b"image" {
        ("image-only", "")
    } else {
        ("not-image", "not-image")
    };
    let required_indicator = |ctx: &mut Ctx| -> String {
        let value = wprs_hooks::apply_filters(
            ctx,
            "wp_required_field_indicator",
            Value::String(b"<span class=\"required\">*</span>".to_vec()),
            &[],
        );
        String::from_utf8_lossy(&value.to_string_bytes()).into_owned()
    };
    let indicator = required_indicator(ctx);
    let message = wprs_hooks::apply_filters(
        ctx,
        "wp_required_field_message",
        Value::String(
            format!("<span class=\"required-field-message\">Required fields are marked {indicator}</span>").into_bytes(),
        ),
        &[],
    );
    let message = String::from_utf8_lossy(&message.to_string_bytes()).into_owned();
    let ind1 = required_indicator(ctx);
    let ind2 = required_indicator(ctx);
    let ind3 = required_indicator(ctx);
    let mut text = String::from(
        r#"
	<p class="media-types"><label><input type="radio" name="media_type" value="image" id="image-only"@@CHK_image-only@@ /> Image</label> &nbsp; &nbsp; <label><input type="radio" name="media_type" value="generic" id="not-image"@@NOCHK_not-image@@ /> Audio, Video, or Other File</label></p>
	<p class="media-types media-types-required-info">@@MSG@@</p>
	<table class="describe "><tbody>
		<tr>
			<th scope="row" class="label" style="width:130px;">
				<label for="src"><span class="alignleft">URL</span> @@IND1@@</label>
				<span class="alignright" id="status_img"></span>
			</th>
			<td class="field"><input id="src" name="src" value="" type="text" required onblur="addExtImage.getImageData()" /></td>
		</tr>

		<tr>
			<th scope="row" class="label">
				<label for="title"><span class="alignleft">Title</span> @@IND2@@</label>
			</th>
			<td class="field"><input id="title" name="title" value="" type="text" required /></td>
		</tr>

		<tr class="not-image"><td></td><td><p class="help">Link text, e.g. &#8220;Ransom Demands (PDF)&#8221;</p></td></tr>

		<tr class="image-only">
			<th scope="row" class="label">
				<label for="alt"><span class="alignleft">Alternative Text</span> @@IND3@@</label>
			</th>
			<td class="field"><input id="alt" name="alt" value="" type="text" required />
			<p class="help">Alt text for the image, e.g. &#8220;The Mona Lisa&#8221;</p></td>
		</tr>
		"#,
    );
    if caption_enabled {
        text.push_str(
            r#"
		<tr class="image-only">
			<th scope="row" class="label">
				<label for="caption"><span class="alignleft">Image Caption</span></label>
			</th>
			<td class="field"><textarea id="caption" name="caption"></textarea></td>
		</tr>"#,
        );
    }
    text.push_str(r#"
		<tr class="align image-only">
			<th scope="row" class="label"><p><label for="align">Alignment</label></p></th>
			<td class="field">
				<input name="align" id="align-none" value="none" onclick="addExtImage.align='align'+this.value" type="radio" />
				<label for="align-none" class="align image-align-none-label">None</label>
				<input name="align" id="align-left" value="left" onclick="addExtImage.align='align'+this.value" type="radio" />
				<label for="align-left" class="align image-align-left-label">Left</label>
				<input name="align" id="align-center" value="center" onclick="addExtImage.align='align'+this.value" type="radio" />
				<label for="align-center" class="align image-align-center-label">Center</label>
				<input name="align" id="align-right" value="right" onclick="addExtImage.align='align'+this.value" type="radio" />
				<label for="align-right" class="align image-align-right-label">Right</label>
			</td>
		</tr>

		<tr class="image-only">
			<th scope="row" class="label">
				<label for="url"><span class="alignleft">Link Image To:</span></label>
			</th>
			<td class="field"><input id="url" name="url" value="" type="text" /><br />

			<button type="button" class="button" value="" onclick="document.forms[0].url.value=null">None</button>
			<button type="button" class="button" value="" onclick="document.forms[0].url.value=document.forms[0].src.value">Link to image</button>
			<p class="help">Enter a link URL or click above for presets.</p></td>
		</tr>
		<tr class="image-only">
			<td></td>
			<td>
				<input type="button" class="button" id="go_button" style="color:#bbb;" onclick="addExtImage.insert()" value="Insert into Post" />
			</td>
		</tr>
		<tr class="not-image">
			<td></td>
			<td>
				@@SUBMIT@@
			</td>
		</tr>
	</tbody></table>"#);
    let checked = |wanted: &str| {
        if wanted == view {
            " checked='checked'"
        } else {
            ""
        }
    };
    let mut text = text
        .replace("@@CHK_image-only@@", checked("image-only"))
        .replace("@@NOCHK_not-image@@", checked("not-image"))
        .replace("@@MSG@@", &message)
        .replace("@@IND1@@", &ind1)
        .replace("@@IND2@@", &ind2)
        .replace("@@IND3@@", &ind3)
        .replace(
            "@@SUBMIT@@",
            "<input type=\"submit\" name=\"insertonlybutton\" id=\"insertonlybutton\" class=\"button\" value=\"Insert into Post\"  />",
        );
    text = text.replace(
        "<table class=\"describe \">",
        &format!("<table class=\"describe {table_class}\">"),
    );
    for name in ["none", "left", "center", "right"] {
        let marker = format!(
            "id=\"align-{name}\" value=\"{name}\" onclick=\"addExtImage.align='align'+this.value\" type=\"radio\""
        );
        let tail = if default_align == name.as_bytes() {
            " checked=\"checked\""
        } else {
            ""
        };
        text = text.replace(&marker, &format!("{marker}{tail}"));
    }
    text.into_bytes()
}
