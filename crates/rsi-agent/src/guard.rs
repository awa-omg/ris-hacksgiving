use std::path::{Component, Path, PathBuf};

use crate::error::AgentError;

pub const FORBIDDEN_DIRECTORIES: [&str; 2] = ["eval", "sealed"];
pub const MAX_NAME_BYTES: usize = 255;
pub const MAX_OUTPUT_NAME_CHARS: usize = 128;

pub fn relative_path(name: &str) -> Result<PathBuf, AgentError> {
    if name.is_empty() || name.len() > MAX_NAME_BYTES {
        return Err(AgentError::PathRejected(
            "el nombre debe tener entre 1 y 255 bytes",
        ));
    }
    if name.contains('\0') || name.contains('\\') {
        return Err(AgentError::PathRejected(
            "backslashes and null bytes are not allowed",
        ));
    }
    if name.starts_with('/') {
        return Err(AgentError::PathRejected("absolute paths are not allowed"));
    }
    let mut relative = PathBuf::new();
    for component in Path::new(name).components() {
        match component {
            Component::Normal(part) => {
                let forbidden = part
                    .to_str()
                    .is_some_and(|text| FORBIDDEN_DIRECTORIES.contains(&text));
                if forbidden {
                    return Err(AgentError::PathRejected(
                        "eval/ y sealed/ nunca son legibles por las acciones",
                    ));
                }
                relative.push(part);
            }
            Component::CurDir => {}
            Component::ParentDir => {
                return Err(AgentError::PathRejected(
                    "parent directory references (..) are not allowed",
                ));
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(AgentError::PathRejected("absolute paths are not allowed"));
            }
        }
    }
    if relative.as_os_str().is_empty() {
        return Err(AgentError::PathRejected("the path is empty"));
    }
    Ok(relative)
}

pub fn output_name(name: &str) -> Result<&str, AgentError> {
    let well_formed = !name.is_empty()
        && name.chars().count() <= MAX_OUTPUT_NAME_CHARS
        && !name.starts_with('.')
        && !name.contains("..")
        && name.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_')
        });
    if well_formed {
        Ok(name)
    } else {
        Err(AgentError::PathRejected(
            "output names allow only letters, digits, dot, hyphen, and underscore",
        ))
    }
}

pub fn ensure_within(path: &Path, allowed: &Path, forbidden: &[PathBuf]) -> Result<(), AgentError> {
    if !path.starts_with(allowed) {
        return Err(AgentError::PathRejected(
            "la ruta resuelve fuera del directorio permitido",
        ));
    }
    if forbidden.iter().any(|root| path.starts_with(root)) {
        return Err(AgentError::PathRejected(
            "eval/ y sealed/ nunca son legibles por las acciones",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_parent_directory_references() {
        assert!(matches!(
            relative_path("../secret.txt"),
            Err(AgentError::PathRejected(_))
        ));
        assert!(matches!(
            relative_path("inbox/../../etc/passwd"),
            Err(AgentError::PathRejected(_))
        ));
    }

    #[test]
    fn rejects_absolute_paths() {
        assert!(matches!(
            relative_path("/etc/passwd"),
            Err(AgentError::PathRejected(_))
        ));
        assert!(matches!(
            relative_path("\\windows"),
            Err(AgentError::PathRejected(_))
        ));
    }

    #[test]
    fn rejects_the_sealed_and_eval_splits_anywhere_in_the_path() {
        assert!(matches!(
            relative_path("data/sealed/test.json"),
            Err(AgentError::PathRejected(_))
        ));
        assert!(matches!(
            relative_path("sealed/pdf/test-001.pdf"),
            Err(AgentError::PathRejected(_))
        ));
        assert!(matches!(
            relative_path("eval/train.json"),
            Err(AgentError::PathRejected(_))
        ));
        assert!(relative_path("sealedish.txt").is_ok());
    }

    #[test]
    fn accepts_plain_relative_names() -> Result<(), AgentError> {
        assert_eq!(
            relative_path("receipt-01.pdf")?,
            PathBuf::from("receipt-01.pdf")
        );
        assert_eq!(
            relative_path("./notas/hoy.txt")?,
            PathBuf::from("notas/hoy.txt")
        );
        Ok(())
    }

    #[test]
    fn output_names_are_single_safe_components() {
        assert!(output_name("resumen.txt").is_ok());
        assert!(output_name("a/b.txt").is_err());
        assert!(output_name("..").is_err());
        assert!(output_name(".oculto").is_err());
        assert!(output_name("con espacio.txt").is_err());
        assert!(output_name("").is_err());
    }

    #[test]
    fn canonical_paths_must_stay_inside_the_area() {
        let allowed = Path::new("/data/inbox");
        let forbidden = vec![PathBuf::from("/data/sealed")];
        assert!(ensure_within(Path::new("/data/inbox/a.pdf"), allowed, &forbidden).is_ok());
        assert!(ensure_within(Path::new("/data/outbox/a.pdf"), allowed, &forbidden).is_err());
        assert!(
            ensure_within(
                Path::new("/data/sealed/a.pdf"),
                Path::new("/data"),
                &forbidden
            )
            .is_err()
        );
    }
}
