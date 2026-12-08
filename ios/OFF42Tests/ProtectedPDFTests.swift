import Foundation
import PDFKit
import XCTest
@testable import OFF42

final class ProtectedPDFTests: XCTestCase {
    private func bytes(_ name: String) throws -> Data {
        let bundle = Bundle(for: ProtectedPDFTests.self)
        let url = bundle.url(forResource: name, withExtension: "pdf")
            ?? bundle.url(forResource: name, withExtension: "pdf", subdirectory: "ProtectedFixtures")
        return try Data(contentsOf: XCTUnwrap(url, name))
    }

    func testOpenOwnerProtectedPDFWithoutPassword() throws {
        // Fixtures contain the same document with two different sets of PDF permissions.
        for (name, editable) in [("protected-owner-aes", true), ("protected-owner-rc4", false)] {
            let data = try bytes(name)
            let info = try AppleProtectedPDF.documentInfo(data)
            XCTAssertEqual(info, try AppleProtectedPDF.info(for: data))
            XCTAssertFalse(info.encrypted)
            XCTAssertEqual(info.editable, editable)
            XCTAssertEqual(info.pages, 2)
            XCTAssertEqual(info.bookmarks, ["Page two", "Parent", "  Подраздел"])
            XCTAssertEqual(info.attachments, ["example.txt", "дополнение.txt"])
            XCTAssertEqual(info.metadata.map(\.key), ["Title", "Author", "Subject", "Keywords", "Creator", "Producer"])
            XCTAssertEqual(info.metadata.map(\.value), ["Platform PDF probe", "Test author", "Synthetic fixture", "alpha, beta", "OFF42 tests", "Fixture builder"])
            // Three additional widgets (read-only, unnamed and push button) are excluded by the editor.
            XCTAssertEqual(info.formFields.map(\.name), ["probe", "Visible check", "Radio button", "Multi", "Select", "Group.Child"])
            XCTAssertEqual(info.formFields.map(\.kind), ["text", "checkbox", "radio", "multi-choice (comma separated)", "choice", "text"])
            XCTAssertEqual(info.formFields.map(\.value), ["form-value", "Yes", "B", "One,Two", "A", "Значение"])
            XCTAssertTrue(try XCTUnwrap(PDFDocument(data: data)?.page(at: 1)?.string).contains("fixture page 2"))
            for extract in [false, true] {
                XCTAssertThrowsError(try AppleProtectedPDF.pageOutput(data, index: 1, extract: extract)) {
                    XCTAssertEqual($0.engineMessage, "Password-protected PDF: use Open")
                }
            }
            XCTAssertEqual(data, try bytes(name))
        }
    }

    func testOwnerProtectedSignaturesRetainOriginalRestriction() throws {
        for name in ["protected-signature", "protected-byte-range"] {
            let input = try bytes(name)
            XCTAssertThrowsError(try AppleProtectedPDF.documentInfo(input)) {
                XCTAssertEqual($0.engineMessage, "signature fields unsupported for editing or encrypted viewing")
            }
        }
    }

    func testLockedPDFDoesNotExposeContent() throws {
        let data = try bytes("protected-locked")
        let info = try AppleProtectedPDF.documentInfo(data)
        XCTAssertTrue(info.encrypted)
        XCTAssertFalse(info.editable)
        XCTAssertEqual(info.pages, 0)
        XCTAssertTrue(info.metadata.isEmpty && info.attachments.isEmpty && info.bookmarks.isEmpty && info.formFields.isEmpty)
        let system = try XCTUnwrap(PDFDocument(data: data))
        XCTAssertTrue(system.isLocked)
        XCTAssertFalse(system.unlock(withPassword: "wrong"))
        XCTAssertTrue(system.unlock(withPassword: "test-reader"))
        XCTAssertEqual(system.pageCount, 2)
    }
}
