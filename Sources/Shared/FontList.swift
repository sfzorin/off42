import AppKit

/// Font pop-ups (approved 2026-12-08): the system's font families, the recently used ones on top.
/// A font the document uses that is not installed stays selectable under its own name.
public enum FontList {
    /// Recently chosen families, newest first (per app, `<prefix>.recentFonts`).
    public static func recents(_ prefix: String) -> [String] {
        UserDefaults.standard.stringArray(forKey: prefix + ".recentFonts") ?? []
    }

    /// Remembers a family chosen by the user.
    public static func noteUsed(_ family: String, prefix: String) {
        var list = recents(prefix).filter { $0 != family }
        list.insert(family, at: 0)
        UserDefaults.standard.set(Array(list.prefix(5)), forKey: prefix + ".recentFonts")
    }

    /// Installed families, without the hidden system ones (".AppleSystemUIFont…").
    public static var families: [String] {
        NSFontManager.shared.availableFontFamilies.filter { !$0.hasPrefix(".") }
    }

    /// Fills a pop-up: recent families, a separator, all families; selects `selected` (added if it is not installed).
    public static func fill(_ popup: NSPopUpButton, selected: String?, prefix: String) {
        let all = families
        let installed = Set(all)
        let recent = recents(prefix).filter(installed.contains)
        popup.removeAllItems()
        let menu = popup.menu ?? NSMenu()
        func add(_ name: String) {
            let item = NSMenuItem(title: name, action: nil, keyEquivalent: "")
            item.representedObject = name
            menu.addItem(item)
        }
        if let selected, !selected.isEmpty, !installed.contains(selected) {
            add(selected)
            menu.addItem(.separator())
        }
        if !recent.isEmpty {
            recent.forEach(add)
            menu.addItem(.separator())
        }
        all.forEach(add)
        if let selected, let item = menu.items.first(where: { ($0.representedObject as? String) == selected }) {
            popup.select(item)
        }
    }

    /// Selects a family, filling the pop-up only when it is empty or lacks that family (selection changes stay cheap).
    public static func select(_ popup: NSPopUpButton, family: String?, prefix: String) {
        if popup.numberOfItems > 0, let family,
           let item = popup.itemArray.first(where: { ($0.representedObject as? String) == family }) {
            popup.select(item)
            return
        }
        fill(popup, selected: family, prefix: prefix)
    }

    /// The family of the selected item.
    public static func selection(of popup: NSPopUpButton) -> String? {
        popup.selectedItem?.representedObject as? String ?? popup.titleOfSelectedItem
    }
}
