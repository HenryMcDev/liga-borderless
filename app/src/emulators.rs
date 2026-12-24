//! Emuladores reconhecidos pelo nome do executável. O jogo em andamento é lido do título da
//! janela, quando o emulador o mostra.

pub struct Emulator {
    pub name: &'static str,
    /// Começo do nome do executável, em minúsculas.
    prefix: &'static str,
    /// Abre o jogo em uma janela própria, separada da janela principal.
    pub separate_window: bool,
}

const fn emulator(prefix: &'static str, name: &'static str) -> Emulator {
    Emulator { name, prefix, separate_window: false }
}

const EMULATORS: &[Emulator] = &[
    Emulator { name: "PCSX2", prefix: "pcsx2", separate_window: true },
    emulator("retroarch", "RetroArch"),
    emulator("dolphin", "Dolphin"),
    emulator("ppsspp", "PPSSPP"),
    emulator("rpcs3", "RPCS3"),
    emulator("duckstation", "DuckStation"),
    emulator("cemu", "Cemu"),
    emulator("xemu", "xemu"),
    emulator("ryujinx", "Ryujinx"),
    emulator("yuzu", "yuzu"),
    emulator("eden", "Eden"),
    emulator("shadps4", "shadPS4"),
    emulator("snes9x", "Snes9x"),
    emulator("project64", "Project64"),
    emulator("epsxe", "ePSXe"),
    emulator("mgba", "mGBA"),
];

pub fn find(key: &str) -> Option<&'static Emulator> {
    let key = key.to_lowercase();
    EMULATORS.iter().find(|emulator| {
        key.strip_prefix(emulator.prefix).is_some_and(|rest| {
            // "eden" não pode reconhecer um jogo chamado "edenfall".
            !rest.starts_with(|next: char| next.is_alphabetic())
                || rest.starts_with("windows")
                || rest.starts_with("qt")
        })
    })
}

/// Nome do jogo mostrado na janela; `None` na janela principal ou sem jogo.
pub fn playing(emulator: &Emulator, title: &str) -> Option<String> {
    let title = title.trim();
    let own = title.to_lowercase().starts_with(&emulator.name.to_lowercase());
    if !own {
        return (!title.is_empty()).then(|| title.to_owned());
    }
    // "Dolphin 2407 | ... | Jogo (ID)" e "PPSSPP v1.17 - ID : Jogo".
    let game = match emulator.name {
        "Dolphin" if title.matches('|').count() >= 3 => title.rsplit('|').next(),
        "PPSSPP" => title.split_once(" : ").map(|(_, game)| game),
        _ => None,
    };
    game.map(|game| game.trim().to_owned()).filter(|game| !game.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_emulators_and_reads_the_game_from_the_title() {
        let pcsx2 = find("pcsx2-qt").unwrap();
        assert_eq!(playing(pcsx2, "PCSX2 v2.8.2"), None);
        assert_eq!(playing(pcsx2, "Shadow of the Colossus").as_deref(), Some("Shadow of the Colossus"));
        let ppsspp = find("PPSSPPWindows64").unwrap();
        assert_eq!(playing(ppsspp, "PPSSPP v1.17 - ULUS10041 : Lumines").as_deref(), Some("Lumines"));
        assert!(find("edenfall").is_none());
        assert!(find("Balatro").is_none());
    }
}
