//! The texts of the plugin, in English and French.

const TEXTS: [(&str, &str, &str); 63] = [
    ("scratch_save", "Keep this script", "Garder ce script"),
    ("scratch_edit", "Script", "Script"),
    ("scratch_saved", "Kept", "Gardés"),
    ("scratch_history", "History", "Historique"),
    ("scratch_name_hint", "Name of the script", "Nom du script"),
    ("scratch_keep", "Keep", "Garder"),
    ("scratch_cancel", "Cancel", "Annuler"),
    ("scratch_run_anyway", "Run anyway", "Exécuter quand même"),
    ("scratch_no_saved", "No script kept: the disk button of the editor keeps the selection, or the whole text", "Aucun script gardé : le bouton disquette de l'éditeur garde la sélection, ou tout le texte"),
    ("scratch_no_history", "Nothing run yet", "Rien d'exécuté pour l'instant"),
    ("scratch_add", "Add to the editor", "Ajouter à l'éditeur"),
    ("scratch_run_this", "Run in the terminal in front", "Exécuter dans le terminal au premier plan"),
    ("scratch_delete", "Delete", "Supprimer"),
    ("scratch_clear", "Clear the history", "Vider l'historique"),
    ("guard_rm", "This deletes files for good (rm -r / -f)", "Ceci supprime des fichiers définitivement (rm -r / -f)"),
    ("guard_sudo", "This runs with the rights of an administrator (sudo)", "Ceci s'exécute avec les droits d'administrateur (sudo)"),
    ("guard_dd", "This writes straight to a device or a file (dd of=)", "Ceci écrit directement sur un périphérique ou un fichier (dd of=)"),
    ("guard_disk", "This formats or overwrites a disk", "Ceci formate ou écrase un disque"),
    ("guard_pipe", "This runs a script downloaded on the fly (curl | sh)", "Ceci exécute un script téléchargé à la volée (curl | sh)"),
    ("guard_chmod", "This changes rights over a whole tree (chmod / chown -R)", "Ceci change les droits de toute une arborescence (chmod / chown -R)"),
    ("guard_git", "This can lose commits or changes (force push, reset --hard, clean -f)", "Ceci peut perdre des commits ou des modifications (push --force, reset --hard, clean -f)"),
    ("guard_fork", "This looks like a fork bomb", "Ceci ressemble à une fork bomb"),
    ("guard_long", "A long script: read it once more before it runs", "Un long script : relisez-le avant de l'exécuter"),
    ("set_scratch_guard", "Ask before the script editor runs something that looks dangerous", "Demander avant que l'éditeur de script exécute ce qui semble dangereux"),

    ("scratch", "Script editor", "Éditeur de script"),
    ("scratch_run", "Run the selection or the block", "Exécuter la sélection ou le bloc"),
    ("scratch_run_all", "Run everything", "Tout exécuter"),
    ("scratch_target", "Runs in", "S'exécute dans"),
    (
        "scratch_no_terminal",
        "No terminal to run in: + opens one",
        "Aucun terminal où exécuter : + en ouvre un",
    ),
    (
        "scratch_full_screen",
        "A program fills the screen of this terminal: nothing was sent",
        "Un programme occupe tout l'écran de ce terminal : rien n'a été envoyé",
    ),
    ("close", "Close", "Fermer"),
    ("new", "New terminal", "Nouveau terminal"),
    ("find", "Find", "Chercher"),
    (
        "find_hint",
        "Find in the terminal",
        "Chercher dans le terminal",
    ),
    (
        "none",
        "No terminal: + opens one",
        "Aucun terminal : + en ouvre un",
    ),
    (
        "failed",
        "The terminal could not start",
        "Le terminal n'a pas pu démarrer",
    ),
    ("not_found", "No result", "Aucun résultat"),
    ("invalid", "Invalid expression", "Expression non valide"),
    ("word_short", "Word", "Mot"),
    ("select_all", "Select all", "Tout sélectionner"),
    ("copy_all", "Copy all output", "Copier toute la sortie"),
    ("clear", "Clear", "Effacer"),
    ("close_terminal", "Close the terminal", "Fermer le terminal"),
    ("rename", "Rename", "Renommer"),
    (
        "name_hint",
        "Name of the terminal (empty: automatic)",
        "Nom du terminal (vide : automatique)",
    ),
    ("prev_tab", "Previous terminal", "Terminal précédent"),
    ("next_tab", "Next terminal", "Terminal suivant"),
    (
        "still_running",
        "is still running. Close the terminal?",
        "tourne encore. Fermer le terminal ?",
    ),
    ("close_anyway", "Close anyway", "Fermer quand même"),
    ("keep", "Keep it", "Le garder"),
    ("ended", "ended", "terminé"),
    ("shell_ended", "The shell ended", "Le shell s’est terminé"),
    ("finished", "Command finished", "Commande terminée"),
    (
        "not_saved",
        "The settings could not be saved",
        "Les réglages n’ont pas pu être enregistrés",
    ),
    ("set_shell", "Shell (command interpreter)", "Shell (interpréteur de commandes)"),
    (
        "set_shell_hint",
        "The shell is the program that reads what you type in the terminal and runs it: bash, zsh, fish… Leave it empty to use your system's ($SHELL), which suits almost everyone. Or give a path, such as /bin/zsh. It applies to the terminals opened from now on.",
        "Le shell est le programme qui lit ce que vous tapez dans le terminal et l'exécute : bash, zsh, fish… Laissez vide pour utiliser celui de votre système ($SHELL), qui convient presque toujours. Ou donnez un chemin, par exemple /bin/zsh. Il s'applique aux terminaux ouverts à partir de maintenant.",
    ),
    ("set_font", "Font", "Police"),
    (
        "set_font_hint",
        "An installed fixed-width font. Default: the editor's.",
        "Une police à chasse fixe installée. Par défaut : celle de l’éditeur.",
    ),
    ("set_size", "Text size", "Taille du texte"),
    ("size_default", "Default", "Par défaut"),
    ("set_history", "Lines of history", "Lignes d’historique"),
    (
        "set_history_hint",
        "For new terminals.",
        "Pour les nouveaux terminaux.",
    ),
    (
        "set_notify",
        "Say when a long command ends out of view",
        "Signaler la fin d’une longue commande hors de vue",
    ),
];

pub fn t(french: bool, key: &str) -> &'static str {
    TEXTS
        .iter()
        .find(|(k, ..)| *k == key)
        .map_or("", |(_, en, fr)| if french { fr } else { en })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every key asked for by the plugin has its two texts.
    #[test]
    fn every_text_exists_in_both_languages() {
        for (key, en, fr) in TEXTS {
            assert!(!en.is_empty() && !fr.is_empty(), "{key}");
        }
        let sources = [
            include_str!("main.rs"),
            include_str!("view.rs"),
            include_str!("tabs.rs"),
        ];
        let asked =
            regex::Regex::new(r#"(?:\bt\(\s*[\w.]+,\s*|\blabel\(|\bhint\()"(\w+)""#).unwrap();
        for source in sources {
            for found in asked.captures_iter(source) {
                assert!(!t(false, &found[1]).is_empty(), "{}", &found[1]);
            }
        }
        for key in [
            "select_all",
            "copy_all",
            "find",
            "clear",
            "new",
            "rename",
            "prev_tab",
            "next_tab",
            "close_terminal",
        ] {
            assert!(!t(true, key).is_empty(), "{key}");
        }
    }
}
