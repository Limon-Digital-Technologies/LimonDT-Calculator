#[cfg(target_os = "windows")]
fn register_calculator_protocol() -> Result<(), String> {
    use std::process::Command;

    let executable = std::env::current_exe()
        .map_err(|error| format!("Could not find Calculator executable: {error}"))?;
    let executable = executable.to_string_lossy();
    let registry_key = r"HKCU\Software\Classes\limon-calculator";
    let open_command_key = format!(r"{registry_key}\shell\open\command");
    let open_command = format!("\"{executable}\" \"%1\"");

    for arguments in [
        vec!["add".to_string(), registry_key.to_string(), "/ve".to_string(), "/d".to_string(), "URL:Limon Calculator".to_string(), "/f".to_string()],
        vec!["add".to_string(), registry_key.to_string(), "/v".to_string(), "URL Protocol".to_string(), "/d".to_string(), String::new(), "/f".to_string()],
        vec!["add".to_string(), open_command_key, "/ve".to_string(), "/d".to_string(), open_command, "/f".to_string()],
    ] {
        let output = Command::new("reg.exe")
            .args(arguments)
            .output()
            .map_err(|error| format!("Could not register Calculator app link: {error}"))?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
        }
    }

    Ok(())
}

struct StorageStartupError(Option<String>);

#[tauri::command]
fn get_storage_warning(
    startup_error: tauri::State<'_, StorageStartupError>,
) -> Option<String> {
    startup_error.0.clone()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(target_os = "windows")]
    if let Err(error) = register_calculator_protocol() {
        eprintln!("[Limon Calculator] Could not register app link: {error}");
    }

    let (context, storage_error) = prepare_storage_context();
    tauri::Builder::default()
        .manage(StorageStartupError(storage_error))
        .invoke_handler(tauri::generate_handler![get_storage_warning])
        .run(context)
        .expect("error while running Limon Calculator");
}

fn prepare_storage_context() -> (tauri::Context<tauri::Wry>, Option<String>) {
    let mut context = tauri::generate_context!();

    #[cfg(target_os = "windows")]
    {
        match shared_storage_root() {
            Ok(Some(root)) => {
                let data_dir = root.join("Data").join("calculator");
                match migrate_webview_data("tech.limon.digital.calculator", &root, &data_dir) {
                    Ok(()) => {
                        context.config_mut().app.app_directories_override =
                            Some(tauri::utils::config::AppDirectoriesOverride::Root(data_dir));
                        return (context, None);
                    }
                    Err(error) => return (context, Some(error)),
                }
            }
            Ok(None) => {}
            Err(error) => return (context, Some(error)),
        }
    }

    (context, None)
}

#[cfg(target_os = "windows")]
fn shared_storage_root() -> Result<Option<std::path::PathBuf>, String> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};

    let current_user = RegKey::predef(HKEY_CURRENT_USER);
    let key = match current_user
        .open_subkey(r"Software\Limon Digital Technologies\Ecosystem")
    {
        Ok(key) => key,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("Could not read the Limon storage location: {error}")),
    };
    let root: String = key
        .get_value("RootPath")
        .map_err(|error| format!("Could not read the Limon storage location: {error}"))?;
    let root = std::path::PathBuf::from(root);
    if !root.is_absolute() {
        return Err("The configured Limon storage location is invalid.".to_string());
    }
    Ok(Some(root))
}

#[cfg(target_os = "windows")]
fn migrate_webview_data(
    identifier: &str,
    root: &std::path::Path,
    destination: &std::path::Path,
) -> Result<(), String> {
    use std::fs;

    let local_data = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .ok_or_else(|| "Windows did not provide the local data directory.".to_string())?;
    let source = local_data.join(identifier);
    let marker = root.join("Data").join("calculator.migration-complete");
    if marker.is_file() {
        return Ok(());
    }

    if destination.exists() {
        if source.exists() && fs::read_dir(destination)
            .map_err(|error| format!("Could not inspect Calculator data: {error}"))?
            .next()
            .is_some()
        {
            return Err("Calculator's shared data folder is not empty; migration was stopped.".to_string());
        }
        if source.exists() {
            fs::remove_dir(destination)
                .map_err(|error| format!("Could not prepare Calculator data migration: {error}"))?;
        } else {
            fs::write(&marker, b"1")
                .map_err(|error| format!("Could not save Calculator migration status: {error}"))?;
            return Ok(());
        }
    }

    if source.is_dir() {
        let staging = destination.with_extension("migrating");
        if staging.exists() {
            return Err("An incomplete Calculator data migration was found; original data is intact.".to_string());
        }
        copy_directory(&source, &staging)
            .map_err(|error| format!("Could not copy Calculator data: {error}"))?;
        fs::rename(&staging, destination)
            .map_err(|error| format!("Could not finish Calculator data migration: {error}"))?;
    } else {
        fs::create_dir_all(destination)
            .map_err(|error| format!("Could not create Calculator data folder: {error}"))?;
    }
    fs::write(&marker, b"1")
        .map_err(|error| format!("Could not save Calculator migration status: {error}"))?;
    Ok(())
}

#[cfg(target_os = "windows")]
fn copy_directory(source: &std::path::Path, destination: &std::path::Path) -> std::io::Result<()> {
    use std::fs;

    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let source_path = entry.path();
        let destination_path = destination.join(entry.file_name());
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "WebView data contains a symbolic link.",
            ));
        }
        if file_type.is_dir() {
            copy_directory(&source_path, &destination_path)?;
        } else if file_type.is_file() {
            fs::copy(source_path, destination_path)?;
        }
    }
    Ok(())
}
