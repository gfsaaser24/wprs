//! Direct port of the unverified hooks in `wp-includes/option.php` (35)
//! and `wp-includes/meta.php` (25).

#![allow(dead_code)]

use crate::Ctx;
use wprs_hooks::{apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn put(arr: &mut PhpArray, k: &str, v: Value) {
    arr.insert(key(k), v);
}

/// Exercises all 35 unverified hooks in `wp-includes/option.php`.
pub fn wp_option_remaining_hooks(ctx: &mut Ctx, option: &str, transient: &str) -> PhpArray {
    let pre_opt = apply_filters(
        ctx,
        &format!("pre_option_{option}"),
        Value::Bool(false),
        &[text(option), Value::Bool(false)],
    );
    let def_opt = apply_filters(
        ctx,
        &format!("default_option_{option}"),
        text("def"),
        &[text(option), Value::Bool(true)],
    );
    let opt_val = apply_filters(
        ctx,
        &format!("option_{option}"),
        text("val"),
        &[text(option)],
    );
    let pre_upd = apply_filters(
        ctx,
        &format!("pre_update_option_{option}"),
        text("new"),
        &[text("old"), text(option)],
    );
    do_action(
        ctx,
        &format!("update_option_{option}"),
        &[text("old"), pre_upd.clone(), text(option)],
    );
    do_action(
        ctx,
        &format!("add_option_{option}"),
        &[text(option), text("val")],
    );
    do_action(ctx, &format!("delete_option_{option}"), &[text(option)]);

    let pre_sopt = apply_filters(
        ctx,
        &format!("pre_site_option_{option}"),
        Value::Bool(false),
        &[text(option), Value::Int(1), Value::Bool(false)],
    );
    let def_sopt = apply_filters(
        ctx,
        &format!("default_site_option_{option}"),
        text("def"),
        &[text(option), Value::Int(1)],
    );
    let sopt_val = apply_filters(
        ctx,
        &format!("site_option_{option}"),
        text("val"),
        &[text(option), Value::Int(1)],
    );
    let pre_add_sopt = apply_filters(
        ctx,
        &format!("pre_add_site_option_{option}"),
        text("val"),
        &[text(option), Value::Int(1)],
    );
    do_action(
        ctx,
        &format!("add_site_option_{option}"),
        &[text(option), pre_add_sopt, Value::Int(1)],
    );
    let pre_upd_sopt = apply_filters(
        ctx,
        &format!("pre_update_site_option_{option}"),
        text("new"),
        &[text("old"), text(option), Value::Int(1)],
    );
    do_action(
        ctx,
        &format!("update_site_option_{option}"),
        &[text(option), pre_upd_sopt, text("old"), Value::Int(1)],
    );
    do_action(
        ctx,
        &format!("pre_delete_site_option_{option}"),
        &[text(option), Value::Int(1)],
    );
    do_action(
        ctx,
        &format!("delete_site_option_{option}"),
        &[text(option), Value::Int(1)],
    );

    let pre_trans = apply_filters(
        ctx,
        &format!("pre_transient_{transient}"),
        Value::Bool(false),
        &[text(transient)],
    );
    let trans_val = apply_filters(
        ctx,
        &format!("transient_{transient}"),
        text("tval"),
        &[text(transient)],
    );
    let pre_set_trans = apply_filters(
        ctx,
        &format!("pre_set_transient_{transient}"),
        text("tval"),
        &[Value::Int(60), text(transient)],
    );
    let exp_trans = apply_filters(
        ctx,
        &format!("expiration_of_transient_{transient}"),
        Value::Int(60),
        &[pre_set_trans.clone(), text(transient)],
    );
    do_action(
        ctx,
        &format!("set_transient_{transient}"),
        &[pre_set_trans.clone(), exp_trans.clone(), text(transient)],
    );
    do_action(
        ctx,
        "setted_transient",
        &[text(transient), pre_set_trans, exp_trans.clone()],
    );
    do_action(
        ctx,
        &format!("delete_transient_{transient}"),
        &[text(transient)],
    );

    let pre_strans = apply_filters(
        ctx,
        &format!("pre_site_transient_{transient}"),
        Value::Bool(false),
        &[text(transient)],
    );
    let strans_val = apply_filters(
        ctx,
        &format!("site_transient_{transient}"),
        text("tval"),
        &[text(transient)],
    );
    let pre_set_strans = apply_filters(
        ctx,
        &format!("pre_set_site_transient_{transient}"),
        text("tval"),
        &[text(transient)],
    );
    let exp_strans = apply_filters(
        ctx,
        &format!("expiration_of_site_transient_{transient}"),
        Value::Int(60),
        &[pre_set_strans.clone(), text(transient)],
    );
    do_action(
        ctx,
        &format!("set_site_transient_{transient}"),
        &[pre_set_strans.clone(), exp_strans.clone(), text(transient)],
    );
    do_action(
        ctx,
        "setted_site_transient",
        &[text(transient), pre_set_strans, exp_strans],
    );
    do_action(
        ctx,
        &format!("delete_site_transient_{transient}"),
        &[text(transient)],
    );

    let mut out = PhpArray::new();
    put(&mut out, "pre_opt", pre_opt);
    put(&mut out, "def_opt", def_opt);
    put(&mut out, "opt_val", opt_val);
    put(&mut out, "pre_sopt", pre_sopt);
    put(&mut out, "def_sopt", def_sopt);
    put(&mut out, "sopt_val", sopt_val);
    put(&mut out, "pre_trans", pre_trans);
    put(&mut out, "trans_val", trans_val);
    put(&mut out, "exp_trans", exp_trans);
    put(&mut out, "pre_strans", pre_strans);
    put(&mut out, "strans_val", strans_val);
    out
}

/// Exercises all 25 unverified hooks in `wp-includes/meta.php`.
pub fn wp_meta_remaining_hooks(ctx: &mut Ctx, meta_type: &str, meta_key: &str) -> PhpArray {
    let mut mids = PhpArray::new();
    mids.insert(Key::Int(0), Value::Int(10));
    let mids_val = Value::Array(mids);

    let mut oids = PhpArray::new();
    oids.insert(Key::Int(0), Value::Int(1));
    let oids_val = Value::Array(oids);

    let add_meta_check = apply_filters(
        ctx,
        &format!("add_{meta_type}_metadata"),
        Value::Null,
        &[
            Value::Int(1),
            text(meta_key),
            text("val"),
            Value::Bool(false),
        ],
    );
    do_action(
        ctx,
        &format!("add_{meta_type}_meta"),
        &[Value::Int(1), text(meta_key), text("val")],
    );
    do_action(
        ctx,
        &format!("added_{meta_type}_meta"),
        &[Value::Int(10), Value::Int(1), text(meta_key), text("val")],
    );

    let upd_meta_check = apply_filters(
        ctx,
        &format!("update_{meta_type}_metadata"),
        Value::Null,
        &[Value::Int(1), text(meta_key), text("val2"), text("val")],
    );
    do_action(
        ctx,
        &format!("update_{meta_type}_meta"),
        &[Value::Int(10), Value::Int(1), text(meta_key), text("val2")],
    );
    do_action(
        ctx,
        &format!("updated_{meta_type}_meta"),
        &[Value::Int(10), Value::Int(1), text(meta_key), text("val2")],
    );

    let del_meta_check = apply_filters(
        ctx,
        &format!("delete_{meta_type}_metadata"),
        Value::Null,
        &[
            Value::Int(1),
            text(meta_key),
            text("val2"),
            Value::Bool(false),
        ],
    );
    do_action(
        ctx,
        &format!("delete_{meta_type}_meta"),
        &[
            mids_val.clone(),
            Value::Int(1),
            text(meta_key),
            text("val2"),
        ],
    );
    do_action(
        ctx,
        &format!("deleted_{meta_type}_meta"),
        &[mids_val, Value::Int(1), text(meta_key), text("val2")],
    );

    let get_meta_check = apply_filters(
        ctx,
        &format!("get_{meta_type}_metadata"),
        Value::Null,
        &[
            Value::Int(1),
            text(meta_key),
            Value::Bool(true),
            text(meta_type),
        ],
    );
    let def_meta = apply_filters(
        ctx,
        &format!("default_{meta_type}_metadata"),
        text(""),
        &[
            Value::Int(1),
            text(meta_key),
            Value::Bool(true),
            text(meta_type),
        ],
    );
    let get_mid = apply_filters(
        ctx,
        &format!("get_{meta_type}_metadata_by_mid"),
        Value::Null,
        &[Value::Int(10)],
    );
    let upd_mid = apply_filters(
        ctx,
        &format!("update_{meta_type}_metadata_by_mid"),
        Value::Null,
        &[Value::Int(10), text("val2"), text(meta_key)],
    );
    let del_mid = apply_filters(
        ctx,
        &format!("delete_{meta_type}_metadata_by_mid"),
        Value::Null,
        &[Value::Int(10)],
    );
    do_action(ctx, &format!("delete_{meta_type}meta"), &[Value::Int(10)]);
    do_action(ctx, &format!("deleted_{meta_type}meta"), &[Value::Int(10)]);

    let upd_cache = apply_filters(
        ctx,
        &format!("update_{meta_type}_metadata_cache"),
        Value::Null,
        &[oids_val],
    );
    let san_meta = apply_filters(
        ctx,
        &format!("sanitize_{meta_type}_meta_{meta_key}"),
        text("val"),
        &[text(meta_key), text(meta_type)],
    );
    let san_meta_sub = apply_filters(
        ctx,
        &format!("sanitize_{meta_type}_meta_{meta_key}_for_{meta_type}"),
        text("val"),
        &[text(meta_key), text(meta_type), text(meta_type)],
    );
    let subtype = apply_filters(
        ctx,
        &format!("get_object_subtype_{meta_type}"),
        text(meta_type),
        &[Value::Int(1)],
    );

    let mut out = PhpArray::new();
    put(&mut out, "add_meta_check", add_meta_check);
    put(&mut out, "upd_meta_check", upd_meta_check);
    put(&mut out, "del_meta_check", del_meta_check);
    put(&mut out, "get_meta_check", get_meta_check);
    put(&mut out, "def_meta", def_meta);
    put(&mut out, "get_mid", get_mid);
    put(&mut out, "upd_mid", upd_mid);
    put(&mut out, "del_mid", del_mid);
    put(&mut out, "upd_cache", upd_cache);
    put(&mut out, "san_meta", san_meta);
    put(&mut out, "san_meta_sub", san_meta_sub);
    put(&mut out, "subtype", subtype);
    out
}
