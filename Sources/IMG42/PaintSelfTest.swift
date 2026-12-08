import AppKit
import ImageIO

/// Drawing ("New Drawing") regressions: brush dabs, stroke opacity, flood fill, flattening, eyedropper, undo,
/// OpenRaster layers. No window is needed.
enum PaintSelfTest {
    static func run() -> Int {
        var count = 0, failed = 0
        func check(_ value: Bool, _ name: String) { count += 1; if !value { failed += 1 }; print(value ? "PASS" : "FAIL", "IMG paint:", name) }
        let red = NSColor(srgbRed: 1, green: 0, blue: 0, alpha: 1)

        // Dab stamping: pixels change inside the radius only.
        if let doc = PaintDocument(width: 64, height: 64), let layer = doc.active,
           let stroke = PaintStroke(tool: .brush, settings: ToolSettings(size: 20, hardness: 1, opacity: 1), color: red, width: 64, height: 64) {
            stroke.stamp(CGPoint(x: 32, y: 32))
            stroke.merge(into: layer.context)
            var outside = 0, insideOpaque = true
            for y in 0..<64 { for x in 0..<64 {
                let d = hypot(CGFloat(x) + 0.5 - 32, CGFloat(y) + 0.5 - 32), a = layer.pixel(x, y)[3]
                if d > 11, a != 0 { outside += 1 }
                if d < 9, a != 255 { insideOpaque = false }
            } }
            check(outside == 0, "a dab leaves pixels outside its radius untouched")
            check(insideOpaque && layer.pixel(32, 32) == [255, 0, 0, 255], "a hard dab paints its colour inside the radius")
            check(layer.pixel(32, 5)[3] == 0 && layer.pixel(5, 32)[3] == 0, "pixels well outside the dab stay transparent")
        } else { check(false, "dab fixture") }

        // Soft dabs fall off towards the edge.
        if let layer = PaintLayer(name: "soft", width: 64, height: 64),
           let stroke = PaintStroke(tool: .brush, settings: ToolSettings(size: 40, hardness: 0, opacity: 1), color: red, width: 64, height: 64) {
            stroke.stamp(CGPoint(x: 32, y: 32))
            stroke.merge(into: layer.context)
            let centre = layer.pixel(32, 32)[3], mid = layer.pixel(42, 32)[3], edge = layer.pixel(51, 32)[3]
            check(centre > mid && mid > edge && centre > 200, "hardness 0 gives a radial falloff (\(centre) > \(mid) > \(edge))")
        } else { check(false, "soft dab fixture") }

        // Stroke opacity does not build up where dabs overlap inside one stroke.
        if let layer = PaintLayer(name: "opacity", width: 100, height: 40),
           let stroke = PaintStroke(tool: .brush, settings: ToolSettings(size: 16, hardness: 1, opacity: 0.5, spacing: 0.1, smoothing: 0),
                                    color: red, width: 100, height: 40) {
            stroke.begin(at: CGPoint(x: 10, y: 20))
            stroke.add(CGPoint(x: 90, y: 20), smooth: false)
            stroke.add(CGPoint(x: 10, y: 20), smooth: false)   // back over the same pixels
            stroke.merge(into: layer.context)
            let a = Int(layer.pixel(50, 20)[3]), b = Int(layer.pixel(20, 20)[3])
            check(abs(a - 128) <= 2 && abs(b - 128) <= 2, "50% stroke stays at 50% where many dabs overlap (alpha \(a), \(b))")
            // A second stroke does build up, as separate strokes should.
            if let second = PaintStroke(tool: .brush, settings: ToolSettings(size: 16, hardness: 1, opacity: 0.5), color: red, width: 100, height: 40) {
                second.stamp(CGPoint(x: 50, y: 20))
                second.merge(into: layer.context)
                check(Int(layer.pixel(50, 20)[3]) > 180, "a second stroke composites over the first")
            }
            // Spacing: an 80-pixel drag at size 16 and spacing 0.1 leaves no gaps along the line.
            check((10...90).allSatisfy { layer.pixel($0, 20)[3] > 100 }, "dabs are spaced closely enough to form a continuous line")
        } else { check(false, "stroke opacity fixture") }

        // Pencil: hard, aliased pixels.
        if let layer = PaintLayer(name: "pencil", width: 20, height: 20),
           let stroke = PaintStroke(tool: .pencil, settings: .defaults(.pencil), color: .black, width: 20, height: 20) {
            stroke.begin(at: CGPoint(x: 2.5, y: 5.5))
            stroke.add(CGPoint(x: 15.5, y: 5.5), smooth: false)
            stroke.merge(into: layer.context)
            let alphas = (0..<20).map { layer.pixel($0, 5)[3] }
            check(alphas[2...15].allSatisfy { $0 == 255 } && layer.pixel(8, 4)[3] == 0 && layer.pixel(8, 6)[3] == 0,
                  "pencil draws a one-pixel, fully opaque line")
        } else { check(false, "pencil fixture") }

        // Eraser removes pixels at its opacity.
        if let layer = PaintLayer(name: "erase", width: 40, height: 40),
           let stroke = PaintStroke(tool: .eraser, settings: ToolSettings(size: 10, hardness: 1, opacity: 1), color: red, width: 40, height: 40) {
            layer.context.setFillColor(PaintColor.cg(red)); layer.context.fill(CGRect(x: 0, y: 0, width: 40, height: 40))
            stroke.stamp(CGPoint(x: 20, y: 20))
            stroke.merge(into: layer.context)
            check(layer.pixel(20, 20)[3] == 0 && layer.pixel(2, 2)[3] == 255, "eraser clears pixels under the dab only")
        } else { check(false, "eraser fixture") }

        // Flood fill with tolerance.
        if let layer = PaintLayer(name: "fill", width: 30, height: 10) {
            let ctx = layer.context
            ctx.setFillColor(CGColor(srgbRed: 0.5, green: 0.5, blue: 0.5, alpha: 1)); ctx.fill(CGRect(x: 0, y: 0, width: 10, height: 10))
            ctx.setFillColor(CGColor(srgbRed: 0.55, green: 0.55, blue: 0.55, alpha: 1)); ctx.fill(CGRect(x: 10, y: 0, width: 10, height: 10))
            ctx.setFillColor(CGColor(srgbRed: 0, green: 0, blue: 0, alpha: 1)); ctx.fill(CGRect(x: 20, y: 0, width: 10, height: 10))
            let before = layer.snapshot()
            let strict = PaintFill.fill(layer, x: 2, y: 2, color: red, opacity: 1, tolerance: 0)
            check(strict == CGRect(x: 0, y: 0, width: 10, height: 10) && layer.pixel(5, 5) == [255, 0, 0, 255] && layer.pixel(12, 5)[0] == 140,
                  "tolerance 0 fills only the identical region")
            layer.restore(before)
            let loose = PaintFill.fill(layer, x: 2, y: 2, color: red, opacity: 1, tolerance: 20)
            check(loose == CGRect(x: 0, y: 0, width: 20, height: 10) && layer.pixel(15, 5) == [255, 0, 0, 255] && layer.pixel(25, 5) == [0, 0, 0, 255],
                  "tolerance 20 spreads into similar pixels and stops at a different colour")
            layer.restore(before)
            PaintFill.fill(layer, x: 25, y: 5, color: .white, opacity: 0.5, tolerance: 0)
            let p = layer.pixel(25, 5)
            check(abs(Int(p[0]) - 128) <= 1 && p[3] == 255, "fill opacity blends with the pixels underneath")
        } else { check(false, "fill fixture") }

        // Flood fill must not leak through a diagonal-free outline.
        if let layer = PaintLayer(name: "ring", width: 20, height: 20) {
            layer.context.setStrokeColor(CGColor(srgbRed: 0, green: 0, blue: 0, alpha: 1))
            layer.context.setShouldAntialias(false)
            layer.context.setLineWidth(2)
            layer.context.stroke(CGRect(x: 5, y: 5, width: 10, height: 10))
            PaintFill.fill(layer, x: 10, y: 10, color: red, opacity: 1, tolerance: 0)
            check(layer.pixel(10, 10) == [255, 0, 0, 255] && layer.pixel(1, 1)[3] == 0, "fill stays inside a closed outline")
        } else { check(false, "ring fixture") }

        // Flattening: visibility, opacity, blend modes and background.
        if let doc = PaintDocument(width: 8, height: 8, background: .white), let bottom = doc.active,
           let top = PaintLayer(name: "top", width: 8, height: 8) {
            bottom.context.setFillColor(PaintColor.cg(red)); bottom.context.fill(CGRect(x: 0, y: 0, width: 4, height: 8))
            top.context.setFillColor(CGColor(srgbRed: 0, green: 0, blue: 1, alpha: 1)); top.context.fill(CGRect(x: 0, y: 0, width: 8, height: 8))
            doc.layers.append(top)
            func sample(_ x: Int, _ y: Int) -> [UInt8] {
                guard let image = doc.flattened() else { return [] }
                return ImagePixelAudit.sample(image, x, y)
            }
            check(sample(1, 1) == [0, 0, 255, 255], "a visible opaque top layer covers the layers under it")
            top.visible = false
            check(sample(1, 1) == [255, 0, 0, 255] && sample(6, 1) == [255, 255, 255, 255], "hidden layers are left out; the background shows")
            top.visible = true; top.opacity = 0.5
            let half = sample(1, 1)
            check(abs(Int(half[0]) - 128) <= 2 && abs(Int(half[2]) - 128) <= 2 && half[3] == 255, "layer opacity blends with what is below")
            top.opacity = 1; top.blend = .multiply
            check(sample(1, 1) == [0, 0, 0, 255] && sample(6, 1) == [0, 0, 255, 255], "multiply darkens: blue × red = black, blue × white = blue")
            top.blend = .screen
            check(sample(1, 1) == [255, 0, 255, 255], "screen lightens: blue screen red = magenta")
            top.blend = .normal
            doc.background = .transparent; top.visible = false
            check(sample(6, 1)[3] == 0, "a transparent background stays transparent")
            // Eyedropper reads the composited colour, not the active layer's.
            top.visible = true; top.opacity = 0.5; doc.background = .white
            let picked = doc.color(atX: 1, y: 1).map { PaintColor.components($0) }
            check(picked.map { abs($0.r - 0.5) < 0.02 && $0.g < 0.02 && abs($0.b - 0.5) < 0.02 && $0.a > 0.99 } == true,
                  "eyedropper reads the composited colour")
            doc.background = .transparent; top.visible = false; bottom.visible = true
            check(doc.color(atX: 6, y: 1) == nil, "eyedropper over transparent pixels reports no colour")
        } else { check(false, "flatten fixture") }

        // Undo restores the layer bytes; redo repeats the stroke.
        if let doc = PaintDocument(width: 48, height: 48), let layer = doc.active {
            let undo = UndoManager()
            undo.groupsByEvent = false
            doc.undoManager = undo
            let original = layer.snapshot()
            undo.beginUndoGrouping()
            let before = layer.snapshot()
            if let stroke = PaintStroke(tool: .brush, settings: ToolSettings(size: 12, hardness: 0.5, opacity: 0.8), color: red, width: 48, height: 48) {
                stroke.begin(at: CGPoint(x: 5, y: 5)); stroke.add(CGPoint(x: 40, y: 40)); stroke.end(at: CGPoint(x: 40, y: 40))
                stroke.merge(into: layer.context)
                doc.commitPixels(layer, before: before, rect: stroke.dirty, name: "Brush")
            }
            undo.endUndoGrouping()
            let painted = layer.snapshot()
            check(painted != original, "the stroke changed the layer")
            undo.undo()
            check(layer.snapshot() == original, "Undo restores the layer bytes exactly")
            undo.redo()
            check(layer.snapshot() == painted, "Redo restores the painted bytes exactly")

            // Structural undo: add, rename, delete, canvas size.
            undo.beginUndoGrouping(); doc.addLayer(); undo.endUndoGrouping()
            check(doc.layers.count == 2 && doc.activeIndex == 1, "Add Layer inserts above the active layer")
            undo.beginUndoGrouping(); doc.deleteLayer(at: 0); undo.endUndoGrouping()
            check(doc.layers.count == 1 && doc.layers[0] !== layer, "Delete Layer removes the layer")
            undo.undo()
            check(doc.layers.count == 2 && doc.layers[0] === layer && layer.snapshot() == painted, "Undo Delete Layer restores it with its pixels")
            undo.beginUndoGrouping(); doc.resizeCanvas(width: 64, height: 32, anchor: CGPoint(x: 0, y: 0)); undo.endUndoGrouping()
            let p55 = Array(painted[(5 * 48 + 5) * 4..<(5 * 48 + 5) * 4 + 4])
            check(doc.width == 64 && doc.height == 32 && layer.width == 64 && layer.pixel(5, 5) == p55 && p55[3] > 0,
                  "Canvas size with a top-left anchor keeps pixels in place")
            undo.undo()
            check(doc.width == 48 && doc.height == 48 && layer.snapshot() == painted, "Undo Canvas Size restores the size and pixels")
            undo.beginUndoGrouping(); doc.resizeCanvas(width: 50, height: 50, anchor: CGPoint(x: 1, y: 1)); undo.endUndoGrouping()
            check(layer.pixel(7, 7) == p55, "a bottom-right anchor shifts pixels by the added size")
            undo.undo()
        } else { check(false, "undo fixture") }

        // OpenRaster round trip keeps layers, names, order, properties and the background.
        if let doc = PaintDocument(width: 40, height: 30, background: .color(NSColor(srgbRed: 0, green: 0.5, blue: 1, alpha: 1))), let first = doc.active {
            first.name = "Sky & \"clouds\""
            first.context.setFillColor(PaintColor.cg(red)); first.context.fill(CGRect(x: 0, y: 0, width: 10, height: 10))
            doc.addLayer(name: "Ink")
            doc.addLayer(name: "Notes")
            doc.layers[2].visible = false
            doc.layers[1].opacity = 0.25
            doc.layers[1].blend = .multiply
            doc.layers[1].locked = true
            let url = FileManager.default.temporaryDirectory.appendingPathComponent("paint-selftest-\(UUID().uuidString).ora")
            defer { try? FileManager.default.removeItem(at: url) }
            do {
                try PaintWindowController.write(doc, to: url, format: .openRaster)
                let back = try PaintOpenRaster.read(url)
                check(back.layers.count == 3 && back.layers.map(\.name) == ["Sky & \"clouds\"", "Ink", "Notes"], "OpenRaster keeps the layer count, names and order")
                check(back.width == 40 && back.height == 30 && back.background == doc.background, "OpenRaster keeps the size and background")
                check(!back.layers[2].visible && abs(back.layers[1].opacity - 0.25) < 0.01 && back.layers[1].blend == .multiply && back.layers[1].locked,
                      "OpenRaster keeps visibility, opacity, blend mode and lock")
                check(back.layers[0].pixel(5, 5) == [255, 0, 0, 255] && back.layers[0].pixel(20, 20)[3] == 0, "OpenRaster keeps layer pixels in place")
                let merged = try OpenRaster.read(url)
                check(merged.width == 40 && ImagePixelAudit.sample(merged, 5, 5) == [255, 0, 0, 255], "the merged image opens in the flattened OpenRaster reader")
            } catch { check(false, "OpenRaster write/read: \(error)") }
            // Flattened formats.
            for format in [PaintSaveFormat.png, .jpeg, .tiff] {
                let out = FileManager.default.temporaryDirectory.appendingPathComponent("paint-selftest-\(UUID().uuidString).\(format.fileExtension)")
                defer { try? FileManager.default.removeItem(at: out) }
                let ok = (try? PaintWindowController.write(doc, to: out, format: format)) != nil
                let image = CGImageSourceCreateWithURL(out as CFURL, nil).flatMap { CGImageSourceCreateImageAtIndex($0, 0, nil) }
                check(ok && image?.width == 40 && image?.height == 30, "\(format.fileExtension.uppercased()) saves the flattened drawing")
            }
        } else { check(false, "OpenRaster fixture") }

        // Background tokens.
        check(PaintBackground(token: "white") == .white && PaintBackground(token: "transparent") == .transparent
              && PaintBackground(token: "#FF0000") == .color(red)
              && PaintBackground(token: "#XYZ") == nil, "background tokens round trip")

        // The window controller's event path (never shown): tools, preview, merge, undo, layer commands.
        if let doc = PaintDocument(width: 200, height: 120) {
            _ = NSApplication.shared
            let controller = PaintWindowController(drawing: doc)
            let undo = controller.undo
            undo.groupsByEvent = false
            func event(_ type: NSEvent.EventType, flags: NSEvent.ModifierFlags = []) -> NSEvent {
                NSEvent.mouseEvent(with: type, location: .zero, modifierFlags: flags, timestamp: 0, windowNumber: 0, context: nil,
                                   eventNumber: 0, clickCount: 1, pressure: 1)!
            }
            func drag(_ from: CGPoint, _ to: CGPoint, flags: NSEvent.ModifierFlags = []) {
                undo.beginUndoGrouping()
                controller.canvasMouseDown(from, event: event(.leftMouseDown, flags: flags))
                for i in 1...10 {
                    let t = CGFloat(i) / 10
                    controller.canvasMouseDragged(CGPoint(x: from.x + (to.x - from.x) * t, y: from.y + (to.y - from.y) * t), event: event(.leftMouseDragged, flags: flags))
                }
                controller.canvasMouseUp(to, event: event(.leftMouseUp, flags: flags))
                undo.endUndoGrouping()
            }
            let layer = doc.layers[0]
            let blank = layer.snapshot()
            controller.setColor(red)
            controller.setTool(.brush)
            drag(CGPoint(x: 20, y: 60), CGPoint(x: 180, y: 60))
            check(layer.pixel(100, 60)[3] > 200 && layer.pixel(100, 10)[3] == 0, "a brush drag in the window paints the active layer along the path")
            check(controller.isDirty || undo.canUndo, "the stroke is undoable")
            undo.undo()
            check(layer.snapshot() == blank, "the window's Undo removes the stroke")
            undo.redo()
            controller.setTool(.eyedropper)
            controller.setColor(.blue)
            controller.canvasMouseDown(CGPoint(x: 100, y: 60), event: event(.leftMouseDown))
            check(PaintColor.hex(controller.color) == "FF0000", "the eyedropper picks the painted colour")
            controller.setTool(.rectangle)
            drag(CGPoint(x: 10, y: 10), CGPoint(x: 50, y: 40))
            check(layer.pixel(10, 25)[3] > 200 && layer.pixel(30, 25)[3] == 0, "the rectangle tool strokes the outline only")
            controller.setTool(.fill)
            undo.beginUndoGrouping()
            controller.canvasMouseDown(CGPoint(x: 30, y: 25), event: event(.leftMouseDown))
            undo.endUndoGrouping()
            check(layer.pixel(30, 25) == [255, 0, 0, 255] && layer.pixel(150, 20)[3] == 0, "the fill tool fills the enclosed area")
            undo.beginUndoGrouping(); controller.addLayerAction(nil); undo.endUndoGrouping()
            check(doc.layers.count == 2 && doc.activeIndex == 1, "Add Layer from the window adds an active layer")
            doc.layers[1].locked = true
            controller.setTool(.brush)
            let lockedBefore = doc.layers[1].snapshot()
            drag(CGPoint(x: 20, y: 100), CGPoint(x: 180, y: 100))
            check(doc.layers[1].snapshot() == lockedBefore, "a locked layer is not painted")
            controller.window?.close()
        } else { check(false, "window fixture") }

        print("IMG paint:", count - failed, "of", count, "passed")
        return failed
    }
}
