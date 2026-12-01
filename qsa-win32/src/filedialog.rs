// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The file dialogs: the system's common item dialogs for opening a file,
//! saving one, and picking a folder.

use std::path::{Path, PathBuf};

use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST,
    FOS_PICKFOLDERS, FileOpenDialog, FileSaveDialog, IFileDialog, IFileOpenDialog, IFileSaveDialog,
    SIGDN_FILESYSPATH,
};
use windows::core::Interface;

use crate::util::{pcwstr, wide};
use crate::window::Hwnd;

/// One entry of the list of file types: what it is called and the pattern
/// it matches, for example `CSV files` and `*.csv`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileFilter {
    /// The name, for people.
    pub name: String,
    /// The pattern; several are separated by semicolons.
    pub pattern: String,
}

impl FileFilter {
    /// A filter.
    pub fn new(name: &str, pattern: &str) -> FileFilter {
        FileFilter {
            name: name.to_string(),
            pattern: pattern.to_string(),
        }
    }
}

/// What the three dialogs have in common: the title, the file types and a
/// file name to start with, then showing the dialog and taking the path
/// that was chosen. `None` if the user cancelled or the dialog could not
/// be shown.
fn run(
    dialog: &IFileDialog,
    owner: Option<Hwnd>,
    title: &str,
    filters: &[FileFilter],
    file_name: &str,
    folder: Option<&Path>,
    options: u32,
) -> Option<PathBuf> {
    prepare(dialog, title, filters, file_name, folder, options);
    // SAFETY: a live dialog object. `Show` returns when the dialog has
    // closed. The path the result gives is allocated by COM and freed here
    // once copied.
    unsafe {
        dialog.Show(owner.map(|owner| owner.0)).ok()?;
        let item = dialog.GetResult().ok()?;
        path_of(&item)
    }
}

/// An item's path in the file system.
fn path_of(item: &windows::Win32::UI::Shell::IShellItem) -> Option<PathBuf> {
    // SAFETY: a live item; the path it gives is allocated by COM and freed
    // here once copied.
    unsafe {
        let path = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let chosen = path.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(path.0 as *const _));
        chosen
    }
}

/// Sets a dialog's title, file types, file name, folder and options.
fn prepare(
    dialog: &IFileDialog,
    title: &str,
    filters: &[FileFilter],
    file_name: &str,
    folder: Option<&Path>,
    options: u32,
) {
    let title = wide(title);
    let file_name = wide(file_name);
    let names: Vec<(Vec<u16>, Vec<u16>)> = filters
        .iter()
        .map(|filter| (wide(&filter.name), wide(&filter.pattern)))
        .collect();
    let specs: Vec<COMDLG_FILTERSPEC> = names
        .iter()
        .map(|(name, pattern)| COMDLG_FILTERSPEC {
            pszName: pcwstr(name),
            pszSpec: pcwstr(pattern),
        })
        .collect();
    // SAFETY: the calls are on a live dialog object; every string and the
    // array of filters live until after the calls that take them, which
    // copy them. `Show` returns when the dialog has closed. The path the
    // result gives is allocated by COM and freed here once copied.
    unsafe {
        let _ = dialog.SetTitle(pcwstr(&title));
        if !specs.is_empty() {
            let _ = dialog.SetFileTypes(&specs);
        }
        if file_name.len() > 1 {
            let _ = dialog.SetFileName(pcwstr(&file_name));
        }
        // The nearest folder that exists: the dialog ignores one that does
        // not.
        if let Some(dir) = folder.and_then(|d| d.ancestors().find(|p| p.is_dir())) {
            let dir = wide(&dir.display().to_string());
            if let Ok(item) = windows::Win32::UI::Shell::SHCreateItemFromParsingName::<
                _,
                _,
                windows::Win32::UI::Shell::IShellItem,
            >(pcwstr(&dir), None)
            {
                let _ = dialog.SetFolder(&item);
            }
        }
        if let Ok(current) = dialog.GetOptions() {
            // Only what is in the file system: a path is what is wanted.
            let _ = dialog.SetOptions(windows::Win32::UI::Shell::FILEOPENDIALOGOPTIONS(
                current.0 | options | FOS_FORCEFILESYSTEM.0,
            ));
        }
    }
}

/// Asks where to save a file. `file_name` is the name to start with, and
/// `extension`, without its dot, is added to a name typed without one.
/// The dialog asks before an existing file is replaced.
pub fn save_file(
    owner: Option<Hwnd>,
    title: &str,
    file_name: &str,
    extension: &str,
    filters: &[FileFilter],
) -> Option<PathBuf> {
    save_file_in(owner, title, file_name, extension, filters, None)
}

/// As [`save_file`], starting in `folder`.
pub fn save_file_in(
    owner: Option<Hwnd>,
    title: &str,
    file_name: &str,
    extension: &str,
    filters: &[FileFilter],
    folder: Option<&Path>,
) -> Option<PathBuf> {
    // SAFETY: the class and the interface are the system's own; COM was
    // initialised for this thread by `App::new`.
    let dialog: IFileSaveDialog =
        unsafe { CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER) }.ok()?;
    let extension = wide(extension);
    if extension.len() > 1 {
        // SAFETY: the string is terminated and outlives the call.
        unsafe {
            let _ = dialog.SetDefaultExtension(pcwstr(&extension));
        }
    }
    let dialog: IFileDialog = dialog.cast().ok()?;
    run(
        &dialog,
        owner,
        title,
        filters,
        file_name,
        folder,
        (FOS_OVERWRITEPROMPT | FOS_PATHMUSTEXIST).0,
    )
}

/// Asks for a file to open, which must exist.
pub fn open_file(owner: Option<Hwnd>, title: &str, filters: &[FileFilter]) -> Option<PathBuf> {
    open_file_in(owner, title, filters, None)
}

/// As [`open_file`], starting in `folder`.
pub fn open_file_in(
    owner: Option<Hwnd>,
    title: &str,
    filters: &[FileFilter],
    folder: Option<&Path>,
) -> Option<PathBuf> {
    // SAFETY: as in `save_file`.
    let dialog: IFileOpenDialog =
        unsafe { CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) }.ok()?;
    let dialog: IFileDialog = dialog.cast().ok()?;
    run(
        &dialog,
        owner,
        title,
        filters,
        "",
        folder,
        FOS_FILEMUSTEXIST.0,
    )
}

/// Asks for any number of files to open, which must exist, starting in
/// `folder`. None if the user cancelled.
pub fn open_files_in(
    owner: Option<Hwnd>,
    title: &str,
    filters: &[FileFilter],
    folder: Option<&Path>,
) -> Vec<PathBuf> {
    use windows::Win32::UI::Shell::FOS_ALLOWMULTISELECT;
    // SAFETY: as in `save_file`.
    let Ok(open) = (unsafe {
        CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
    }) else {
        return Vec::new();
    };
    let Ok(dialog) = open.cast::<IFileDialog>() else {
        return Vec::new();
    };
    prepare(
        &dialog,
        title,
        filters,
        "",
        folder,
        (FOS_FILEMUSTEXIST | FOS_ALLOWMULTISELECT).0,
    );
    // SAFETY: live dialog objects; `Show` returns when the dialog has
    // closed, and the results are read after.
    unsafe {
        if dialog.Show(owner.map(|o| o.0)).is_err() {
            return Vec::new();
        }
        let Ok(items) = open.GetResults() else {
            return Vec::new();
        };
        let n = items.GetCount().unwrap_or(0);
        (0..n)
            .filter_map(|i| items.GetItemAt(i).ok())
            .filter_map(|item| path_of(&item))
            .collect()
    }
}

/// Asks for a folder.
pub fn pick_folder(owner: Option<Hwnd>, title: &str) -> Option<PathBuf> {
    pick_folder_in(owner, title, None)
}

/// As [`pick_folder`], starting in `folder`.
pub fn pick_folder_in(owner: Option<Hwnd>, title: &str, folder: Option<&Path>) -> Option<PathBuf> {
    // SAFETY: as in `save_file`.
    let dialog: IFileOpenDialog =
        unsafe { CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) }.ok()?;
    let dialog: IFileDialog = dialog.cast().ok()?;
    run(&dialog, owner, title, &[], "", folder, FOS_PICKFOLDERS.0)
}
