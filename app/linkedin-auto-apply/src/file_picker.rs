//! Seletor nativo de ficheiros (PDF) sem dependências que rebentem os testes.
//!
//! O `rfd` 0.10 (via `windows` 0.37) provoca `STATUS_ACCESS_VIOLATION` em
//! qualquer binário de teste que o linke neste ambiente, por isso usamos
//! diretamente a API clássica `GetOpenFileNameW` do Windows.

use std::path::{Path, PathBuf};

#[cfg(windows)]
mod imp {
    use super::*;
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR,
        OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };

    const FILTER_TEXT: &str = "Documentos PDF (*.pdf)\0*.pdf\0Todos os ficheiros (*.*)\0*.*\0\0";
    const TITLE_TEXT: &str = "Escolher currículo (PDF)";

    const PDF_EXT: &[u16] = &[b'p' as u16, b'd' as u16, b'f' as u16, 0];

    fn utf16z(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Converte o buffer devolvido pela API (UTF-16 terminado em NUL).
    pub(super) fn buffer_to_path(buf: &[u16]) -> Option<PathBuf> {
        let end = buf.iter().position(|c| *c == 0)?;
        if end == 0 {
            return None;
        }
        Some(PathBuf::from(String::from_utf16_lossy(&buf[..end])))
    }

    pub fn pick_pdf(current: Option<&Path>) -> Option<PathBuf> {
        let mut file = vec![0u16; 1024];
        let initial_dir = current
            .filter(|p| p.is_file())
            .and_then(|p| p.parent())
            .map(|p| utf16z(&p.to_string_lossy()));
        let title = utf16z(TITLE_TEXT);
        let filter = utf16z(FILTER_TEXT);

        let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
        ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        ofn.lpstrFilter = filter.as_ptr();
        ofn.nFilterIndex = 1;
        ofn.lpstrFile = file.as_mut_ptr();
        ofn.nMaxFile = file.len() as u32;
        ofn.lpstrTitle = title.as_ptr();
        ofn.lpstrDefExt = PDF_EXT.as_ptr();
        if let Some(dir) = initial_dir.as_ref() {
            ofn.lpstrInitialDir = dir.as_ptr();
        }
        ofn.Flags = OFN_EXPLORER
            | OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_NOCHANGEDIR
            | OFN_HIDEREADONLY;

        let ok = unsafe { GetOpenFileNameW(&mut ofn) };
        if ok == 0 {
            return None;
        }
        buffer_to_path(&file)
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;

    pub fn pick_pdf(_current: Option<&Path>) -> Option<PathBuf> {
        None
    }
}

/// Abre o seletor nativo e devolve o PDF escolhido.
///
/// `current` é usado apenas para abrir o diálogo na pasta do CV atual.
pub fn pick_pdf(current: Option<&Path>) -> Option<PathBuf> {
    imp::pick_pdf(current)
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    #[test]
    fn buffer_decodes_until_nul() {
        let mut buf = Vec::new();
        for c in "C:\\docs\\cv.pdf".encode_utf16() {
            buf.push(c);
        }
        buf.push(0);
        buf.extend_from_slice(&[b'x' as u16, 0]);
        let path = super::imp::buffer_to_path(&buf).expect("path");
        assert_eq!(path.display().to_string(), "C:\\docs\\cv.pdf");
    }

    #[cfg(windows)]
    #[test]
    fn empty_buffer_is_none() {
        assert!(super::imp::buffer_to_path(&[0, 0]).is_none());
    }
}
