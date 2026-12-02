use anyhow::{Context, Result};
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::path::{Path, PathBuf};

/// Grava um ficheiro de forma atómica: escreve num temporário na mesma pasta
/// e só depois substitui o destino. Evita JSON truncado a meio de uma escrita.
pub fn write_atomic(path: &str, bytes: &[u8]) -> Result<()> {
    let target = Path::new(path);
    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("criando diretório {}", parent.display()))?;
        }
    }

    let tmp = temp_path(target);
    std::fs::write(&tmp, bytes).with_context(|| format!("escrevendo {}", tmp.display()))?;

    // `fs::rename` substitui o destino no Unix e no Windows (MoveFileEx).
    std::fs::rename(&tmp, target)
        .with_context(|| format!("substituindo {} por {}", target.display(), tmp.display()))?;
    Ok(())
}

fn temp_path(target: &Path) -> PathBuf {
    let file_name = target
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("dados");
    let pid = std::process::id();
    target.with_file_name(format!(".{file_name}.{pid}.tmp"))
}

/// Copia o ficheiro atual para `<nome>.bak` antes de uma gravação.
/// Devolve o caminho do backup, se existia algo para copiar.
pub fn backup(path: &str) -> Result<Option<PathBuf>> {
    let source = Path::new(path);
    if !source.exists() {
        return Ok(None);
    }

    let file_name = source
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("dados");
    let backup = source.with_file_name(format!("{file_name}.bak"));
    std::fs::copy(source, &backup)
        .with_context(|| format!("criando backup {}", backup.display()))?;
    Ok(Some(backup))
}

/// Serializa e guarda JSON com backup prévio + escrita atómica.
pub fn save_json<T: Serialize + ?Sized>(path: &str, value: &T) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(value).context("serializando JSON")?;
    backup(path)?;
    write_atomic(path, &bytes)
}

/// Carrega JSON tolerante a falhas.
///
/// - Ficheiro inexistente: devolve o default sem erro (primeira execução).
/// - Ficheiro inválido: move-o para `<nome>.invalid-<timestamp>.bak`, devolve
///   o default e uma mensagem explicativa para a UI. Nunca apaga sem deixar
///   uma cópia recuperável.
pub fn load_json_report<T>(path: &str) -> (T, Option<String>)
where
    T: DeserializeOwned + Default,
{
    let raw = match std::fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return (T::default(), None);
        }
        Err(e) => {
            return (
                T::default(),
                Some(format!("Não foi possível ler {path}: {e}")),
            );
        }
    };

    match serde_json::from_str::<T>(&raw) {
        Ok(value) => (value, None),
        Err(e) => {
            let backup = invalid_backup_path(path);
            let backup_note = match std::fs::rename(path, &backup) {
                Ok(()) => format!("A cópia inválida ficou em {}", backup.display()),
                Err(rename_err) => format!(
                    "Não foi possível guardar uma cópia de segurança ({rename_err}). \
                     Corrija ou remova {path} manualmente."
                ),
            };
            (
                T::default(),
                Some(format!(
                    "{path} contém JSON inválido ({e}). {backup_note} \
                     O app arrancou com os valores por omissão."
                )),
            )
        }
    }
}

fn invalid_backup_path(path: &str) -> PathBuf {
    let p = Path::new(path);
    let file_name = p.file_name().and_then(|s| s.to_str()).unwrap_or("dados");
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    p.with_file_name(format!("{file_name}.invalid-{stamp}.bak"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Debug, Default, Deserialize, Serialize, PartialEq)]
    struct Dummy {
        name: String,
        value: u32,
    }

    fn temp_file(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("laa-persist-{}-{}", std::process::id(), name));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("dados.json")
    }

    #[test]
    fn atomic_roundtrip_and_backup() {
        let path = temp_file("roundtrip");
        let path_str = path.to_string_lossy().to_string();

        let first = Dummy {
            name: "um".into(),
            value: 1,
        };
        save_json(&path_str, &first).unwrap();

        let loaded: Dummy = load_json_report(&path_str).0;
        assert_eq!(loaded, first);

        let second = Dummy {
            name: "dois".into(),
            value: 2,
        };
        save_json(&path_str, &second).unwrap();

        let loaded: Dummy = load_json_report(&path_str).0;
        assert_eq!(loaded, second);

        let backup = path.with_file_name("dados.json.bak");
        assert!(
            backup.exists(),
            "backup deve existir após a segunda escrita"
        );
        let backup_json: Dummy =
            serde_json::from_str(&std::fs::read_to_string(backup).unwrap()).unwrap();
        assert_eq!(backup_json, first);

        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn invalid_json_is_preserved_as_backup() {
        let path = temp_file("invalid");
        let path_str = path.to_string_lossy().to_string();
        std::fs::write(&path, "{ isto não é json }").unwrap();

        let (value, report) = load_json_report::<Dummy>(&path_str);
        assert_eq!(value, Dummy::default());
        assert!(report.is_some());
        assert!(!path.exists(), "o ficheiro inválido deve ser movido");

        let parent = path.parent().unwrap();
        let backups: Vec<_> = std::fs::read_dir(parent)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .contains("dados.json.invalid-")
            })
            .collect();
        assert_eq!(backups.len(), 1);

        let _ = std::fs::remove_dir_all(parent);
    }

    #[test]
    fn missing_file_is_not_an_error() {
        let path = temp_file("missing");
        let (value, report) = load_json_report::<Dummy>(&path.to_string_lossy());
        assert_eq!(value, Dummy::default());
        assert!(report.is_none());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
