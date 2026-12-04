#import <PDFKit/PDFKit.h>
#import <CoreGraphics/CoreGraphics.h>
#include <stdbool.h>
#include <stdint.h>

// PDFKit supplies searchable text, the displayed rotation, clipping and annotations
// from the immutable original. The core's separate rendering snapshot supplies content.
void *off42_pdf_source_open(const uint8_t *bytes, size_t length, size_t page_count) {
    @autoreleasepool {
        @try {
            NSData *data = [NSData dataWithBytes:bytes length:length];
            PDFDocument *document = [[PDFDocument alloc] initWithData:data];
            if (!document || document.isLocked || document.pageCount != page_count) return NULL;
            return (__bridge_retained void *)document;
        } @catch (NSException *exception) { return NULL; }
    }
}

void off42_pdf_source_close(void *source) {
    @autoreleasepool { (void)CFBridgingRelease(source); }
}

bool off42_pdf_classify(void *source, size_t index, bool *has_text, uint8_t *quarter_turns) {
    @autoreleasepool {
        @try {
            PDFPage *page = [(__bridge PDFDocument *)source pageAtIndex:index];
            if (!page || !page.pageRef) return false;
            NSString *text = page.string;
            NSCharacterSet *visible = NSCharacterSet.whitespaceAndNewlineCharacterSet.invertedSet;
            *has_text = text && [text rangeOfCharacterFromSet:visible].location != NSNotFound;
            NSInteger angle = ((page.rotation % 360) + 360) % 360;
            if (angle % 90) return false;
            *quarter_turns = (uint8_t)(angle / 90);
            return true;
        } @catch (NSException *exception) { return false; }
    }
}

// The caller holds immutable snapshot bytes until it releases the CGPDFDocument.
CGPDFDocumentRef off42_pdf_renderer_open(const uint8_t *bytes, size_t length, size_t page_count) {
    CGDataProviderRef provider = CGDataProviderCreateWithData(NULL, bytes, length, NULL);
    if (!provider) return NULL;
    CGPDFDocumentRef document = CGPDFDocumentCreateWithProvider(provider);
    CGDataProviderRelease(provider);
    if (document && CGPDFDocumentGetNumberOfPages(document) != page_count) {
        CGPDFDocumentRelease(document);
        return NULL;
    }
    return document;
}

void off42_pdf_renderer_close(CGPDFDocumentRef document) {
    CGPDFDocumentRelease(document);
}

// The bitmap is white outside the displayed CropBox. CoreGraphics paints the base
// content, then visible annotation bounds are masked so covered pixels cannot enter OCR.
static bool drawPage(CGContextRef context, CGPDFPageRef snapshot, PDFPage *original,
                     uint32_t width, uint32_t height) {
    CGRect media = CGPDFPageGetBoxRect(snapshot, kCGPDFMediaBox);
    if (CGRectIsEmpty(media) || CGRectIsInfinite(media) || CGPDFPageGetRotationAngle(snapshot) != 0) return false;
    CGFloat w = media.size.width, h = media.size.height;
    NSInteger rotation = ((original.rotation % 360) + 360) % 360;
    CGAffineTransform turn;
    switch (rotation) {
        case 0:   turn = CGAffineTransformIdentity; break;
        case 90:  turn = CGAffineTransformMake(0, -1, 1, 0, 0, w); break;
        case 180: turn = CGAffineTransformMake(-1, 0, 0, -1, w, h); break;
        case 270: turn = CGAffineTransformMake(0, 1, -1, 0, h, 0); break;
        default: return false;
    }
    CGContextSetRGBFillColor(context, 1, 1, 1, 1);
    CGContextFillRect(context, CGRectMake(0, 0, width, height));
    CGContextScaleCTM(context, width / (rotation % 180 ? h : w), height / (rotation % 180 ? w : h));
    CGContextConcatCTM(context, turn);
    CGContextTranslateCTM(context, -media.origin.x, -media.origin.y);
    CGRect crop = CGPDFPageGetBoxRect(original.pageRef, kCGPDFCropBox);
    CGRect visible = CGRectIntersection(media, crop);
    if (CGRectIsEmpty(visible)) return true;
    CGContextClipToRect(context, visible);
    CGContextDrawPDFPage(context, snapshot);
    CGContextSetShouldAntialias(context, false);
    for (PDFAnnotation *annotation in original.annotations) {
        if (!annotation.shouldDisplay && ![annotation.type hasSuffix:@"Redact"]) continue;
        CGContextFillRect(context, annotation.bounds);
    }
    return true;
}

bool off42_pdf_render(CGPDFDocumentRef document, void *source, size_t index, uint32_t width,
                      uint32_t height, uint8_t *rgba, size_t length) {
    if (!width || !height || (uint64_t)width * height > 4000000 ||
        length != (uint64_t)width * height * 4 || index >= CGPDFDocumentGetNumberOfPages(document)) return false;
    CGPDFPageRef page = CGPDFDocumentGetPage(document, index + 1);
    if (!page) return false;
    CGColorSpaceRef rgb = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    if (!rgb) return false;
    CGContextRef context = CGBitmapContextCreate(rgba, width, height, 8, (size_t)width * 4, rgb,
                                                  kCGBitmapByteOrder32Big | kCGImageAlphaPremultipliedLast);
    CGColorSpaceRelease(rgb);
    if (!context) return false;
    @autoreleasepool {
        @try {
            PDFPage *original = [(__bridge PDFDocument *)source pageAtIndex:index];
            return original.pageRef && drawPage(context, page, original, width, height);
        } @catch (NSException *exception) {
            return false;
        } @finally {
            CGContextRelease(context);
        }
    }
}
