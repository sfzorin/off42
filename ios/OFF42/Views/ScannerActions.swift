#if SCANNER_EDITION
import SwiftUI
import UniformTypeIdentifiers
import VisionKit

/// SCN42's camera (approved 2026-12-08, canvas page 12): the system document camera finds the page edges and takes
/// the picture by itself, pages pile up with a count until Save; text is then recognised on the device. Page images
/// from Files go the same way. With `target` the pages are added to that open scan.
struct ScanCapture: ViewModifier {
    @Environment(AppModel.self) private var model
    @Binding var scanning: Bool
    @Binding var importing: Bool
    var target: OpenedFile? = nil

    func body(content: Content) -> some View {
        content
            .fullScreenCover(isPresented: $scanning) {
                DocumentCamera { result in
                    scanning = false
                    switch result {
                    case .success(let images): Task { await model.addScan(images: images, to: target) }
                    case .failure(let error): model.notify(error.localizedDescription, error: true)
                    case nil: break
                    }
                }
                .ignoresSafeArea()
            }
            .fileImporter(isPresented: $importing, allowedContentTypes: [.image], allowsMultipleSelection: true) { result in
                Task {
                    do {
                        let urls = try result.get()
                        if let target {
                            let images = urls.compactMap { url -> UIImage? in
                                let scoped = url.startAccessingSecurityScopedResource()
                                defer { if scoped { url.stopAccessingSecurityScopedResource() } }
                                return (try? Data(contentsOf: url)).flatMap(UIImage.init(data:))
                            }
                            await model.addScan(images: images, to: target)
                        } else {
                            await model.importScanPages(urls)
                        }
                    } catch let error as CocoaError where error.code == .userCancelled {
                        return
                    } catch {
                        model.notify(error.localizedDescription, error: true)
                    }
                }
            }
    }
}

/// "Add pages" in an open scan: the camera again, the new pages go to the end.
struct AddScanPagesButton: View {
    let file: OpenedFile
    @State private var scanning = false
    @State private var importing = false

    var body: some View {
        Menu {
            Button { scanning = true } label: { Label(tr("scan_pages"), suite: "scanner") }
                .disabled(!VNDocumentCameraViewController.isSupported)
                .accessibilityIdentifier("scan-more")
            Button { importing = true } label: { Label(tr("scan_import_images"), suite: "picture") }
                .accessibilityIdentifier("scan-more-images")
        } label: {
            Label(tr("scan_add_pages"), suite: "plus")
        }
        .accessibilityIdentifier("scan-add-pages")
        .modifier(ScanCapture(scanning: $scanning, importing: $importing, target: file))
    }
}

private struct DocumentCamera: UIViewControllerRepresentable {
    let completion: (Result<[UIImage], Error>?) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(completion) }

    func makeUIViewController(context: Context) -> VNDocumentCameraViewController {
        let controller = VNDocumentCameraViewController()
        controller.delegate = context.coordinator
        return controller
    }

    func updateUIViewController(_ controller: VNDocumentCameraViewController, context: Context) {}

    final class Coordinator: NSObject, VNDocumentCameraViewControllerDelegate {
        let completion: (Result<[UIImage], Error>?) -> Void
        init(_ completion: @escaping (Result<[UIImage], Error>?) -> Void) { self.completion = completion }

        func documentCameraViewControllerDidCancel(_ controller: VNDocumentCameraViewController) { completion(nil) }

        func documentCameraViewController(_ controller: VNDocumentCameraViewController, didFailWithError error: Error) {
            completion(.failure(error))
        }

        func documentCameraViewController(_ controller: VNDocumentCameraViewController, didFinishWith scan: VNDocumentCameraScan) {
            completion(.success((0..<scan.pageCount).map { scan.imageOfPage(at: $0) }))
        }
    }
}
#endif
