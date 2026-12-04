import AppKit

/// Runs each edited window's normal close sheet before replying to AppKit's quit request.
@MainActor
public final class WindowQuitReview {
    private var reviewing = false

    public nonisolated init() {}

    public func decide<Window: NSWindowController>(
        reply: @escaping (Bool) -> Void,
        ready: @escaping () -> Bool = { true },
        next: @escaping () -> Window?,
        review: @escaping (Window, @escaping (Bool) -> Void) -> Void
    ) -> NSApplication.TerminateReply {
        if reviewing { return .terminateLater }
        guard ready() else { return .terminateCancel }
        guard next() != nil else { return .terminateNow }
        reviewing = true
        func finish(_ approved: Bool) {
            reviewing = false
            reply(approved)
        }
        func advance() {
            guard ready() else { finish(false); return }
            guard let controller = next() else { finish(true); return }
            controller.showWindow(nil)
            guard controller.window?.attachedSheet == nil else { finish(false); return }
            review(controller) { approved in
                guard approved else { finish(false); return }
                controller.close()
                DispatchQueue.main.async { advance() }
            }
        }
        DispatchQueue.main.async { advance() }
        return .terminateLater
    }
}
