// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! QS/400 Access for Desktop.

#![cfg_attr(windows, windows_subsystem = "windows")]

use std::path::{Path, PathBuf};

#[cfg(not(windows))]
use fltk::app;
#[cfg(not(windows))]
use fltk::prelude::*;
use qsa_config::ConfigDir;
use qsa_config::settings::Geometry;
use qsaccess::app::{AppState, Shared};
use qsaccess::mainwin::{self, Task, Ui};
use qsaccess::request::Request;
use qsaccess::{about, ipc, log};

struct Args {
    ui_sampler: Option<String>,
    snapshot: Option<PathBuf>,
    view: Option<String>,
    config_dir: Option<PathBuf>,
    rest: Vec<String>,
}

fn parse_args() -> Args {
    let mut args = Args {
        ui_sampler: None,
        snapshot: None,
        view: None,
        config_dir: None,
        rest: Vec::new(),
    };
    let mut it = std::env::args().skip(1).peekable();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--ui-sampler" => {
                let part = it.next_if(|p| !p.starts_with("--"));
                args.ui_sampler = Some(part.unwrap_or_default());
            }
            "--snapshot" => args.snapshot = it.next().map(PathBuf::from),
            "--view" => args.view = it.next(),
            "--config-dir" => args.config_dir = it.next().map(PathBuf::from),
            _ => args.rest.push(a),
        }
    }
    args
}

fn main() {
    qsa_ui::theme::pin_font_rendering();
    let args = parse_args();
    let dir = match &args.config_dir {
        Some(d) => Some(ConfigDir::at(d)),
        None => ConfigDir::default_location(),
    };
    log::init(dir.as_ref().map(|d| d.path().to_owned()));
    // The 5250 crate logs negotiation at debug level; QSACCESS_LOG=trace adds
    // record bytes, QSACCESS_LOG=info leaves negotiation out.
    let level = match std::env::var("QSACCESS_LOG").as_deref() {
        Ok("trace") => tn5250::log::Level::Trace,
        Ok("info") => tn5250::log::Level::Info,
        _ => tn5250::log::Level::Debug,
    };
    tn5250::log::set_sink(level, |l, text| log::line(&format!("{} {text}", l.name())));
    // `qsaccess run <file.qdx>`: a saved transfer, then exit.
    if args.rest.first().map(String::as_str) == Some("run") {
        let code = qsaccess::transfer::cli::run(&args.rest[1..], dir);
        std::process::exit(code as i32);
    }
    let mut request = Request::parse(&args.rest);
    if request.record.is_none()
        && let Some(p) = std::env::var_os("QSACCESS_RECORD")
    {
        let p = PathBuf::from(p);
        request.record = Some(std::path::absolute(&p).unwrap_or(p));
    }
    if !request.unknown.is_empty() {
        qsaccess::log!("arguments not understood: {:?}", request.unknown);
    }

    // Single instance: a second launch hands its request to the first and
    // exits. Tool modes (sampler, snapshot) always run on their own.
    let tool_mode = args.ui_sampler.is_some() || args.snapshot.is_some();
    let mut server = None;
    if !tool_mode {
        let started = ipc::Endpoint::for_user(dir.as_ref().map(|d| d.path()))
            .and_then(|ep| ipc::start(&ep, &request.to_args()));
        match started {
            Ok(ipc::Startup::Secondary) => {
                qsaccess::log!("handed the request to the running instance; exiting");
                return;
            }
            Ok(ipc::Startup::Primary(s)) => server = Some(s),
            Err(e) => qsaccess::log!("single-instance endpoint not available: {e}"),
        }
    }

    #[cfg(not(windows))]
    let app = app::App::default();
    if let Err(e) = qsa_ui::theme::init() {
        qsaccess::log!("fonts not loaded: {e}");
    }
    // A QAD message's ID in Message Details opens the message in Help.
    qsa_ui::msgdetails::set_message_help(qsaccess::help::show_message);

    if let Some(part) = &args.ui_sampler {
        let m = qsa_msg::message(qsa_msg::id::NOT_AVAILABLE, &[]);
        // On Windows a message box and the details dialog are the common
        // controls', which run themselves.
        #[cfg(windows)]
        match part.as_str() {
            "message" => {
                qsa_ui::msgdetails::message_box(&m).run(None);
                return;
            }
            "details" => {
                qsa_ui::msgdetails::show_details(None, &m);
                return;
            }
            _ => return,
        }
        #[cfg(not(windows))]
        let mut win = match part.as_str() {
            "details" => qsa_ui::msgdetails::details_window(&m),
            "message" => qsa_ui::msgdetails::message_box(&m).build().0,
            _ => qsa_ui::sampler::build(),
        };
        #[cfg(not(windows))]
        {
            qsa_ui::propdialog::center_on(&mut win, None);
            win.show();
            if let Some(path) = &args.snapshot {
                snap(&win, path);
                return;
            }
            app.run().unwrap();
            return;
        }
    }

    // Everything saved in Documents is in one folder: what an earlier
    // release kept in others is moved there before anything reads it.
    let adopted = if args.snapshot.is_none() {
        qsaccess::app::adopt_documents()
    } else {
        Default::default()
    };
    let mut loaded = AppState::load(dir);
    loaded.follow_documents(&adopted);
    let state = loaded.shared();
    let (ui, rx) = mainwin::build(state.clone());
    // The main window keeps the size it last had, and always opens in the
    // middle of the screen.
    if let Some(g) = state.borrow().settings.window
        && args.snapshot.is_none()
    {
        let (_, _, sw, sh) = qsa_ui::rt::work_area();
        ui.set_size(g.w.clamp(320, sw.max(320)), g.h.clamp(240, sh.max(240)));
    }
    ui.centre();

    if let Some(path) = &args.snapshot {
        ui.show();
        snapshot(&state, &ui, args.view.as_deref(), path);
        return;
    }

    let (args_tx, args_rx) = std::sync::mpsc::channel::<(Vec<String>, ipc::Link)>();
    let _server = server.map(|s| {
        s.spawn(move |received, link| {
            let _ = args_tx.send((received, link));
            qsa_ui::rt::awake();
        })
    });

    // A double-click opens only what it names; the main window stays hidden
    // until it is asked for.
    let mut main_shown = false;
    if !request.opens_window() {
        ui.show();
        main_shown = true;
        let (x, y, w, h) = ui.geometry();
        qsaccess::log!(
            "main window at {x},{y} {w}x{h}, in work area {:?}",
            qsa_ui::rt::work_area()
        );
    }
    mainwin::report_startup_errors(&ui);
    serve(&ui, &state, &request, None, &mut main_shown);
    // FLTK's wait says whether any of its own windows is shown, and the
    // main window (on Windows) is not one: the loop ends by the check at
    // its end, which knows every kind of window.
    loop {
        qsa_ui::rt::wait();
        while let Some(action) = rx.recv() {
            ui.handle(action);
        }
        qsaccess::session::pump();
        qsaccess::printer::pump();
        qsaccess::splf::pump();
        qsaccess::messages::pump();
        qsaccess::runsql::pump();
        qsaccess::manager::pump();
        qsaccess::certs::pump();
        qsaccess::macros::editor::pump();
        qsaccess::qap::pump(&ui);
        ui.refresh_recent();
        while let Ok((received, link)) = args_rx.try_recv() {
            qsaccess::log!("request from another instance: {received:?}");
            let r = Request::parse(&received);
            serve(&ui, &state, &r, Some(link), &mut main_shown);
        }
        if !ui.shown()
            && !qsaccess::session::any_open()
            && !qsaccess::printer::any_open()
            && !qsaccess::splf::any_open()
            && !qsaccess::messages::any_open()
            && !qsaccess::manager::shown()
            && !qsaccess::certs::shown()
            && !qsaccess::help::shown()
            && !qsaccess::macros::editor::any_open()
            && !qsaccess::runsql::any_open()
            && !qsaccess::schemas::any_open()
            && !qsaccess::ifs::any_open()
            && !qsaccess::transfer::download::any_open()
            && !qsaccess::transfer::upload::any_open()
        {
            break;
        }
    }

    qsaccess::splf::output::remove_temporary();
    let mut st = state.borrow_mut();
    if main_shown {
        let (x, y, w, h) = ui.geometry();
        st.settings.window = Some(Geometry { x, y, w, h });
    }
    if let Some(name) = ui.selected_system() {
        st.settings.last_system = name;
    }
    if let Err(e) = st.save_settings() {
        qsaccess::log!("settings not saved: {e}");
    }
}

/// Does what a launch asked for, `link` the one it came on from another
/// instance. A request that opens nothing raises the main window.
fn serve(ui: &Ui, state: &Shared, r: &Request, link: Option<ipc::Link>, main_shown: &mut bool) {
    if r.quit {
        qsaccess::log!("asked to quit");
        qsaccess::session::close_all();
        qsaccess::printer::close_all();
        qsaccess::manager::close();
        qsaccess::certs::close();
        qsaccess::help::close();
        qsaccess::macros::editor::close_all();
        ui.hide();
        return;
    }
    if let Some(p) = &r.record {
        state.borrow_mut().record_next = Some(p.clone());
    }
    if let (Some(path), Some(link)) = (&r.run, link) {
        qsaccess::transfer::cli::serve(state, path, link, true);
        return;
    }
    for p in &r.open {
        qsaccess::open::open_path(state, p, ui.parent());
    }
    if r.session_manager {
        ui.run(Task::SessionManager);
    }
    if !r.opens_window() {
        ui.show();
        *main_shown = true;
    }
}

/// Draws one view for a screenshot and writes it to `path`.
fn snapshot(state: &Shared, ui: &mainwin::Ui, view: Option<&str>, path: &Path) {
    use qsa_ui::goldens::View;
    let v: View = match view {
        Some("about") => about::view(),
        Some("sysconfig") => qsaccess::sysconfig::view(state),
        Some(v) if v.starts_with("properties") => {
            let tab = v
                .rsplit(':')
                .next()
                .and_then(|t| t.parse().ok())
                .unwrap_or(0);
            let sys = state
                .borrow()
                .systems
                .as_slice()
                .first()
                .cloned()
                .unwrap_or_default();
            let title = format!("System Properties - {}", sys.name);
            qsaccess::properties::view(&title, &sys, tab)
        }
        _ => ui.view(),
    };
    let img = match v {
        #[cfg(not(windows))]
        View::Fltk(mut win) => {
            win.show();
            for _ in 0..20 {
                qsa_ui::rt::wait_for(0.02);
            }
            qsa_ui::snapshot::capture(&win)
        }
        View::Image(take) => take(),
    };
    if let Err(e) = qsa_ui::snapshot::write_png(path, &img) {
        qsaccess::log!("{}: {e}", path.display());
        std::process::exit(1);
    }
}

/// Lets the window draw, writes it to `path` as PNG, and returns.
#[cfg(not(windows))]
fn snap(win: &fltk::window::Window, path: &Path) {
    for _ in 0..20 {
        qsa_ui::rt::wait_for(0.02);
    }
    let img = qsa_ui::snapshot::capture(win);
    if let Err(e) = qsa_ui::snapshot::write_png(path, &img) {
        qsaccess::log!("{}: {e}", path.display());
        std::process::exit(1);
    }
}
