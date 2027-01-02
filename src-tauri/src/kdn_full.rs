//! The app itself, without its windows, for `scripts/kdn-full-tests.mjs`: the
//! real queue, KDN installs, library, Undo, add-ons and Verify on tauri's mock
//! runtime, told what to do one JSON line at a time on stdin and answering on
//! stdout with a line that starts with `@@ `. Killing the program is a crash,
//! starting it again with the same data folder is the next start.
//!
//! `KDN_FULL` is `{site, token, id, library, backups}`: a local kryo.to, a
//! session of a local account, the app identifier whose data folder is used
//! (its own, never the installed app's) and the library and backup folders.

use super::*;
use std::io::{BufRead, Write};

#[derive(Deserialize)]
struct Setup {
    site: String,
    token: String,
    id: String,
    library: PathBuf,
    backups: PathBuf,
}

#[test]
#[ignore = "driven by scripts/kdn-full-tests.mjs"]
fn the_app_does_what_it_is_told() {
    let Some(setup) = std::env::var_os("KDN_FULL") else { return };
    let setup: Setup = serde_json::from_str(&setup.to_string_lossy()).unwrap();
    assert!(setup.site.starts_with("http://localhost:") || setup.site.starts_with("http://127.0.0.1:"), "local sites only");
    assert!(setup.id.starts_with("to.kryo.kdntest."), "an app folder of the test's own");
    let mut context = tauri::test::mock_context(tauri::test::noop_assets());
    context.config_mut().identifier = setup.id.clone();
    let app = tauri::test::mock_builder()
        .manage(crate::library::Running::default())
        .manage(downloads::Downloads::new())
        .manage(crate::storage::Moving::default())
        .build(context)
        .unwrap();
    let app = app.handle().clone();
    std::fs::create_dir_all(app.path().app_data_dir().unwrap()).unwrap();
    *crate::system::TEST_SESSION.lock().unwrap() = Some(setup.token.clone());
    let mut settings = crate::settings::load(&app);
    settings.catalog_endpoint = setup.site.clone();
    settings.library_dir = setup.library.to_string_lossy().into_owned();
    settings.update_backup_dir = setup.backups.to_string_lossy().into_owned();
    settings.ask_install_folder = false;
    crate::settings::write(&app, &settings).unwrap();

    // As the app starts (lib.rs `setup`), in its order.
    crate::logging::init(&app);
    downloads::init(&app);
    crate::game_update::recover_on_start(&app);

    let say = |v: serde_json::Value| {
        let mut out = std::io::stdout().lock();
        // A line of its own, whatever the test harness printed before it.
        writeln!(out, "\n@@ {v}").unwrap();
        out.flush().unwrap();
    };
    say(serde_json::json!({ "ready": true, "data": app.path().app_data_dir().unwrap() }));
    for line in std::io::stdin().lock().lines() {
        let ask: serde_json::Value = serde_json::from_str(&line.unwrap()).unwrap();
        say(match tauri::async_runtime::block_on(answer(&app, &ask)) {
            Ok(v) => serde_json::json!({ "ok": v }),
            Err(e) => serde_json::json!({ "error": e }),
        });
    }
}

async fn answer<R: Runtime>(app: &AppHandle<R>, ask: &serde_json::Value) -> Result<serde_json::Value, String> {
    let text = |name: &str| ask[name].as_str().unwrap_or_default().to_string();
    let list = |name: &str| ask[name].as_array().map(|l| l.iter().filter_map(|x| x.as_str().map(str::to_string)).collect::<Vec<_>>());
    let game = || crate::library::load(app)?.iter().find(|g| g.slug.as_deref() == Some(text("slug").as_str())).cloned().ok_or("That game is not in the library.".to_string());
    let rows = || {
        let ids: Vec<String> = downloads::ids_for_test(app);
        ids.iter().filter_map(|id| downloads::snapshot(app, id)).collect::<Vec<_>>()
    };
    let done = serde_json::json!(true);
    Ok(match text("do").as_str() {
        // The Store's Download, the library's Update.
        "install" => {
            let (slug, release) = (text("slug"), ask["release"].as_str().map(str::to_string));
            downloads::enqueue_release(app, &slug, ask["title"].as_str().map(str::to_string), release.clone(), false)?;
            let row = rows().into_iter().find(|d| d.slug.as_deref() == Some(slug.as_str()) && d.addon_release.is_none() && d.release == release && d.status != Status::Installed).ok_or("no row for it")?;
            // The answer to "which DLC and languages?".
            if row.may_ask_parts {
                downloads::download_pick_parts(app.clone(), row.id.clone(), list("parts"))?;
            }
            serde_json::json!(row.id)
        }
        "addons" => {
            let session = crate::phone::session(app)?;
            let listing = crate::phone::listing(&session, &text("slug")).await?;
            serde_json::json!(crate::addons::enqueue(app, &game()?, &listing, &list("ids").unwrap_or_default())?)
        }
        "parts" => serde_json::json!(kdn_set_parts(app.clone(), game()?.id, list("parts").unwrap_or_default())?),
        "pause" => {
            downloads::download_pause(app.clone(), app.state(), text("id"));
            done
        }
        "cancel" => {
            downloads::download_cancel(app.clone(), app.state(), text("id"));
            done
        }
        "resume" => {
            downloads::download_resume(app.clone(), text("id"))?;
            done
        }
        "undo" => {
            crate::game_update::game_update_undo(app.clone(), text("slug"))?;
            done
        }
        "addonUndo" => serde_json::json!(crate::addons::addon_undo(app.clone(), game()?.id, text("file"))?.addons.len()),
        "verify" => serde_json::to_value(kdn_verify(app.clone(), game()?.id).await?).unwrap(),
        "rows" => serde_json::to_value(rows()).unwrap(),
        "library" => serde_json::to_value(crate::library::load(app)?).unwrap(),
        other => return Err(format!("no such step: {other}")),
    })
}
