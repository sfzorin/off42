// Exercise the generated Swift bindings used by the iPad app, without opening a window.
import Foundation
import PDFKit

let args = CommandLine.arguments
precondition(args.count == 4)
let input = URL(fileURLWithPath: args[1])
let bytes = try Data(contentsOf: input)
let saved: Data
switch args[3] {
case "pdf":
    let page = 1
    let original = PDFDocument(data: bytes)!.page(at: page)!
    let rotated = try pdfPageOutput(bytes: bytes, index: UInt32(page), extract: false)
    saved = try pdfPageOutput(bytes: rotated, index: UInt32(page), extract: true)
    let extracted = PDFDocument(data: saved)!
    precondition(extracted.pageCount == 1 && extracted.page(at: 0)!.rotation == (original.rotation + 90) % 360)
    precondition(extracted.page(at: 0)!.string == original.string)
case "image":
    let original = try imageOutput(bytes: bytes, action: "info", format: "png")
    let left = try imageOutput(bytes: original, action: "rotate_left", format: "png")
    let restored = try imageOutput(bytes: left, action: "rotate", format: "png")
    precondition(left != original && restored == original)
    let mirrored = try imageOutput(bytes: original, action: "flip_vertical", format: "png")
    let upright = try imageOutput(bytes: mirrored, action: "flip_vertical", format: "png")
    precondition(mirrored != original && upright == original)
    saved = try imageOutput(bytes: mirrored, action: "info", format: "webp")
    let decoded = try imageOutput(bytes: saved, action: "info", format: "png")
    precondition(decoded[16..<24] == mirrored[16..<24])
default:
    var field = try officeRead(bytes: bytes, ext: input.pathExtension, index: 0, address: "C3")
    field.text = args[3] == "book" ? "=20+23" : field.text + "!"
    saved = try officeWrite(bytes: bytes, ext: input.pathExtension, index: 0, address: "C3", field: field)
}
try saved.write(to: URL(fileURLWithPath: args[2]))
