// Exercise the very same generated Swift bindings used by the iPad app.
import Foundation
let args = CommandLine.arguments
precondition(args.count == 4)
let input = URL(fileURLWithPath: args[1])
let bytes = try Data(contentsOf: input)
var field = try officeRead(bytes: bytes, ext: input.pathExtension, index: 0, address: "C3")
field.text = args[3] == "book" ? "=20+23" : field.text + "!"
let saved = try officeWrite(bytes: bytes, ext: input.pathExtension, index: 0, address: "C3", field: field)
try saved.write(to: URL(fileURLWithPath: args[2]))
