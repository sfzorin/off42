#if SCANNER_EDITION
import SwiftUI
import UniformTypeIdentifiers
import VisionKit

/// SCN42 creates a PDF from the system document camera or from image files picked in Files.
struct ScannerActions: View {
    @Environment(AppModel.self) private var model
    @State private var showingCamera = false
    @State private var importingImages = false

    var body: some View {
        Button {
            showingCamera = true
        } label: {
            Label(tr("scan_pages"), systemImage: "document.viewfinder")
        }
        .disabled(!VNDocumentCameraViewController.isSupported)
        .accessibilityIdentifier("scan-pages")
        .fullScreenCover(isPresented: $showingCamera) {
            DocumentCamera { result in
                showingCamera = false
                switch result {
                case .success(let bytes):
                    Task { await model.addScan(bytes) }
                case .failure(let error):
                    model.notify(error.localizedDescription, error: true)
                case nil: break
                }
            }
        }
        Button {
            importingImages = true
        } label: {
            Label(tr("scan_import_images"), systemImage: "photo.stack")
        }
        .accessibilityIdentifier("scan-import-images")
        .fileImporter(isPresented: $importingImages, allowedContentTypes: [.image], allowsMultipleSelection: true) { result in
            Task {
                do {
                    let urls = try result.get()
                    await model.importScanPages(urls)
                } catch let error as CocoaError where error.code == .userCancelled {
                    return
                } catch {
                    model.notify(error.localizedDescription, error: true)
                }
            }
        }
    }
}

private struct DocumentCamera: UIViewControllerRepresentable {
    let completion: (Result<Data, Error>?) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(completion) }

    func makeUIViewController(context: Context) -> VNDocumentCameraViewController {
        let controller = VNDocumentCameraViewController()
        controller.delegate = context.coordinator
        return controller
    }

    func updateUIViewController(_ controller: VNDocumentCameraViewController, context: Context) {}

    final class Coordinator: NSObject, VNDocumentCameraViewControllerDelegate {
        let completion: (Result<Data, Error>?) -> Void
        init(_ completion: @escaping (Result<Data, Error>?) -> Void) { self.completion = completion }

        func documentCameraViewControllerDidCancel(_ controller: VNDocumentCameraViewController) { completion(nil) }

        func documentCameraViewController(_ controller: VNDocumentCameraViewController, didFailWithError error: Error) {
            completion(.failure(error))
        }

        func documentCameraViewController(_ controller: VNDocumentCameraViewController, didFinishWith scan: VNDocumentCameraScan) {
            completion(Result { try ScanPDF.make(count: scan.pageCount) { scan.imageOfPage(at: $0) } })
        }
    }
}
#endif
