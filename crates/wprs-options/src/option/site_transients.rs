//! Single-site get/set/delete_site_transient from pinned option.php.
use super::{
    OptionError, site, string,
    transients::{TransientContext, expired, invalid_key, timeout},
};
use wprs_hooks::{apply_filters, do_action};
use wprs_php::Value;

pub fn get<C: TransientContext>(ctx: &mut C, name: &str) -> Result<Value, OptionError> {
    let transient = string(name.as_bytes());
    let pre = apply_filters(
        ctx,
        &format!("pre_site_transient_{name}"),
        Value::Bool(false),
        std::slice::from_ref(&transient),
    );
    if pre != Value::Bool(false) {
        return Ok(pre);
    }
    let flags = ctx.option_flags();
    let value = if flags.external_cache || flags.installing {
        ctx.cache()
            .get(&transient, b"site-transient", false)
            .map_err(invalid_key)?
            .value
    } else {
        let option = format!("_site_transient_{name}");
        let mut value = None;
        // Unlike ordinary transients, these three core keys skip timeout
        // checks; every other site transient checks even when autoloaded.
        if !matches!(name, "update_core" | "update_plugins" | "update_themes") {
            let timeout_name = format!("_site_transient_timeout_{name}");
            site::prime(ctx, &[&option, &timeout_name])?;
            let expires = site::get(ctx, &timeout_name, Value::Bool(false))?;
            if expires != Value::Bool(false) && expired(&expires, ctx.unix_time()?)? {
                site::delete(ctx, &option)?;
                site::delete(ctx, &timeout_name)?;
                value = Some(Value::Bool(false));
            }
        }
        match value {
            Some(value) => value,
            None => site::get(ctx, &option, Value::Bool(false))?,
        }
    };
    Ok(apply_filters(
        ctx,
        &format!("site_transient_{name}"),
        value,
        &[transient],
    ))
}

pub fn delete<C: TransientContext>(ctx: &mut C, name: &str) -> Result<bool, OptionError> {
    let transient = string(name.as_bytes());
    do_action(
        ctx,
        &format!("delete_site_transient_{name}"),
        std::slice::from_ref(&transient),
    );
    let flags = ctx.option_flags();
    let result = if flags.external_cache || flags.installing {
        ctx.cache()
            .delete(&transient, b"site-transient")
            .map_err(invalid_key)?
    } else {
        let result = site::delete(ctx, &format!("_site_transient_{name}"))?;
        if result {
            site::delete(ctx, &format!("_site_transient_timeout_{name}"))?;
        }
        result
    };
    if result {
        do_action(ctx, "deleted_site_transient", &[transient]);
    }
    Ok(result)
}

pub fn set<C: TransientContext>(
    ctx: &mut C,
    name: &str,
    value: Value,
    expiration: &Value,
) -> Result<bool, OptionError> {
    if ctx
        .hooks()
        .has("setted_site_transient", None, None)
        .to_bool()
    {
        return Err(OptionError::Unsupported(
            "deprecated site transient hook diagnostic adapter",
        ));
    }
    let transient = string(name.as_bytes());
    // This hook has two arguments; ordinary pre_set_transient has three.
    let value = apply_filters(
        ctx,
        &format!("pre_set_site_transient_{name}"),
        value,
        std::slice::from_ref(&transient),
    );
    let expiration = apply_filters(
        ctx,
        &format!("expiration_of_site_transient_{name}"),
        Value::Int(expiration.to_int()),
        &[value.clone(), transient.clone()],
    );
    let flags = ctx.option_flags();
    let result = if flags.external_cache || flags.installing {
        ctx.cache()
            .set(
                &transient,
                value.clone(),
                b"site-transient",
                expiration.to_int(),
            )
            .map_err(invalid_key)?
    } else {
        let option = format!("_site_transient_{name}");
        let timeout_name = format!("_site_transient_timeout_{name}");
        site::prime(ctx, &[&option, &timeout_name])?;
        if site::get(ctx, &option, Value::Bool(false))? == Value::Bool(false) {
            if expiration.to_bool() {
                let expires = timeout(ctx, &expiration)?;
                site::add(ctx, &timeout_name, expires)?;
            }
            site::add(ctx, &option, value.clone())?
        } else {
            if expiration.to_bool() {
                let expires = timeout(ctx, &expiration)?;
                site::update(ctx, &timeout_name, expires)?;
            }
            site::update(ctx, &option, value.clone())?
        }
    };
    if result {
        do_action(
            ctx,
            &format!("set_site_transient_{name}"),
            &[value.clone(), expiration.clone(), transient.clone()],
        );
        do_action(ctx, "set_site_transient", &[transient, value, expiration]);
    }
    Ok(result)
}
