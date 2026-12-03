// swift-tools-version:5.9
import PackageDescription
import Foundation

// App extensions start in NSExtensionMain instead of main.
let extensionEntry = ["-Xlinker", "-e", "-Xlinker", "_NSExtensionMain"]

// Distribution builds use scripts/build-mac.sh to link the shared Rust image codec.
let imageLibrary = Context.environment["OFF42_MAC_IMAGE_LIBRARY"]

// DOC42 edits Markdown and HTML through the shared Rust document core (scripts/build-mac.sh builds it). Without the
// library DOC42 still builds, and converts Markdown/HTML on opening instead of editing their source.
let packageRoot = URL(fileURLWithPath: #filePath).deletingLastPathComponent().path
let markupLibrary = Context.environment["OFF42_MAC_MARKUP_LIBRARY"]
    ?? ["\(packageRoot)/rust/target/mobile-release/libdoc42_core.a"].first { FileManager.default.fileExists(atPath: $0) }

// Suite42: PDF42, DOC42, XLS42, IMG42, PPT42, SCN42. Every app shares Kit42 (menus, toolbar, look, localization).
let package = Package(
    name: "Suite42",
    platforms: [.macOS(.v14)],
    products: [
        .library(name: "Kit42", targets: ["Kit42"]),
        .executable(name: "PDF42", targets: ["PDF42"]),
        .executable(name: "XLS42", targets: ["XLS42"]),
        .executable(name: "DOC42", targets: ["DOC42"]),
        .executable(name: "IMG42", targets: ["IMG42"]),
        .executable(name: "PPT42", targets: ["PPT42"]),
        .executable(name: "SCN42", targets: ["SCN42"]),
        // PKCS#11 smart-card helper: runs the card's middleware module out of process (x86_64 under Rosetta if needed).
        .executable(name: "P11Bridge42", targets: ["P11Bridge42"]),
        // Quick Look extension binaries, packaged as .appex bundles by build.sh.
        .executable(name: "QLPreview42", targets: ["QLPreview42"]),
        .executable(name: "QLThumbnail42", targets: ["QLThumbnail42"]),
    ],
    targets: [
        .target(name: "Kit42", path: "Sources/Kit42", resources: [.copy("Resources/Translations"), .copy("Resources/Technical"), .copy("Resources/Labels")]),
        // Works with the Command Line Tools alone, without the XCTest framework in full Xcode.
        .executableTarget(name: "localization42audit", dependencies: ["Kit42"], path: "Tests/Kit42Tests"),
        .executableTarget(name: "production42audit", dependencies: ["Kit42"], path: "Tests/ProductionTests"),
        .executableTarget(name: "PDF42", dependencies: ["Kit42"], path: "Sources/PDF42"),
        .executableTarget(name: "XLS42", dependencies: ["Kit42"], path: "Sources/XLS42"),
        .systemLibrary(name: "COff42Markup", path: "Sources/COff42Markup"),
        .executableTarget(name: "DOC42", dependencies: markupLibrary == nil ? ["Kit42"] : ["Kit42", "COff42Markup"], path: "Sources/DOC42",
                          swiftSettings: markupLibrary == nil ? [] : [.define("OFF42_MAC_MARKUP_CORE")],
                          linkerSettings: markupLibrary.map { [.unsafeFlags([$0])] } ?? []),
        .systemLibrary(name: "COff42Image", path: "Sources/COff42Image"),
        .executableTarget(name: "IMG42", dependencies: imageLibrary == nil ? ["Kit42"] : ["Kit42", "COff42Image"],
                          path: "Sources/IMG42", swiftSettings: imageLibrary == nil ? [] : [.define("OFF42_MAC_IMAGE_CORE")],
                          linkerSettings: imageLibrary.map { [.unsafeFlags([$0])] } ?? []),
        .executableTarget(name: "PPT42", dependencies: ["Kit42"], path: "Sources/PPT42"),
        .executableTarget(name: "SCN42", dependencies: ["Kit42"], path: "Sources/SCN42"),
        .executableTarget(name: "P11Bridge42", path: "Sources/P11Bridge42"),
        // Quick Look for formats macOS shows as plain text or not at all: Markdown, OpenDocument spreadsheets, TSV.
        .target(name: "Previews42", dependencies: ["Kit42"], path: "Sources/Previews42"),
        .executableTarget(name: "QLPreview42", dependencies: ["Previews42"], path: "Sources/QLPreview42",
                          linkerSettings: [.linkedFramework("QuickLookUI"), .unsafeFlags(extensionEntry)]),
        .executableTarget(name: "QLThumbnail42", dependencies: ["Previews42"], path: "Sources/QLThumbnail42",
                          linkerSettings: [.linkedFramework("QuickLookThumbnailing"), .unsafeFlags(extensionEntry)]),
        // Development tool: renders previews/thumbnails to files without Quick Look.
        .executableTarget(name: "ql42render", dependencies: ["Previews42"], path: "Sources/ql42render"),
    ]
)
