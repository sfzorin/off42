#import <Foundation/Foundation.h>
#import <ImageIO/ImageIO.h>
#import <Vision/Vision.h>
#include <stdbool.h>

// Keep the observations and coordinates available to callers that need more than plain text.
API_AVAILABLE(macos(10.15))
static NSArray<VNRecognizedTextObservation *> *recognizeImage(CGImageRef image,
        CGImagePropertyOrientation orientation, NSError **error) {
    VNRecognizeTextRequest *request = [VNRecognizeTextRequest new];
    request.recognitionLevel = VNRequestTextRecognitionLevelAccurate;
    request.usesLanguageCorrection = YES;
    if (@available(macOS 13.0, *)) {
        request.automaticallyDetectsLanguage = YES;
    }
    NSArray<NSString *> *supported;
    if (@available(macOS 12.0, *)) {
        supported = [request supportedRecognitionLanguagesAndReturnError:error];
    } else {
        supported = [VNRecognizeTextRequest supportedRecognitionLanguagesForTextRecognitionLevel:request.recognitionLevel
                                                            revision:request.revision error:error];
    }
    if (!supported) return nil;
    NSMutableArray *preferred = [NSMutableArray array];
    for (NSString *language in @[@"ru-RU", @"en-US", @"tr-TR"]) {
        if ([supported containsObject:language]) [preferred addObject:language];
    }
    if (preferred.count) request.recognitionLanguages = preferred;
    VNImageRequestHandler *handler = [[VNImageRequestHandler alloc] initWithCGImage:image
                                                     orientation:orientation options:@{}];
    if (![handler performRequests:@[request] error:error]) return nil;
    return request.results;
}

static NSString *readImage(CGImageSourceRef source, NSString **failure) {
    NSString *type = (__bridge NSString *)CGImageSourceGetType(source);
    if (!type || ![@[@"public.png", @"public.jpeg", @"public.tiff", @"com.microsoft.bmp"] containsObject:type]) {
        *failure = @"Expected a PNG, JPEG, TIFF or BMP image";
        return nil;
    }
    size_t count = CGImageSourceGetCount(source);
    if (count != 1) {
        *failure = count ? @"Multiple image frames or TIFF pages are unsupported" : @"Could not decode image";
        return nil;
    }
    NSDictionary *properties = CFBridgingRelease(CGImageSourceCopyPropertiesAtIndex(source, 0, NULL));
    NSUInteger width = [properties[(__bridge NSString *)kCGImagePropertyPixelWidth] unsignedIntegerValue];
    NSUInteger height = [properties[(__bridge NSString *)kCGImagePropertyPixelHeight] unsignedIntegerValue];
    if (!width || !height || width > 16384 || height > 16384 || width * height > 64000000) {
        *failure = @"Invalid image dimensions or image exceeds the 64 megapixel limit";
        return nil;
    }
    NSNumber *orientation = properties[(__bridge NSString *)kCGImagePropertyOrientation];
    NSInteger exif = orientation ? orientation.integerValue : kCGImagePropertyOrientationUp;
    if (exif < 1 || exif > 8) {
        *failure = @"Invalid EXIF image orientation";
        return nil;
    }
    NSDictionary *options = @{(__bridge NSString *)kCGImageSourceShouldCacheImmediately: @YES};
    CGImageRef image = CGImageSourceCreateImageAtIndex(source, 0, (__bridge CFDictionaryRef)options);
    if (!image || CGImageSourceGetStatus(source) != kCGImageStatusComplete ||
            CGImageSourceGetStatusAtIndex(source, 0) != kCGImageStatusComplete) {
        if (image) CGImageRelease(image);
        *failure = @"Could not decode complete image";
        return nil;
    }
    @try {
        if (@available(macOS 10.15, *)) {
            NSError *error = nil;
            NSArray<VNRecognizedTextObservation *> *observations = recognizeImage(image, (CGImagePropertyOrientation)exif, &error);
            if (!observations) {
                *failure = [NSString stringWithFormat:@"Apple Vision recognition failed: %@",
                                                      error.localizedDescription ?: @"no recognition result"];
                return nil;
            }
            NSMutableArray *lines = [NSMutableArray arrayWithCapacity:observations.count];
            for (VNRecognizedTextObservation *observation in observations) {
                NSString *line = [observation topCandidates:1].firstObject.string;
                if (line.length) [lines addObject:line];
            }
            return [lines componentsJoinedByString:@"\n"];
        }
        *failure = @"Apple Vision text recognition requires macOS 10.15 or later";
        return nil;
    } @finally {
        CGImageRelease(image);
    }
}

// Copies UTF-8 bytes synchronously to Rust, keeping Objective-C objects on this side of the ABI.
bool off42_vision_recognize(const uint8_t *bytes, size_t length,
        void (*receive)(void *, const uint8_t *, size_t), void *output) {
    @autoreleasepool {
        NSData *data = [NSData dataWithBytesNoCopy:(void *)bytes length:length freeWhenDone:NO];
        CGImageSourceRef source = CGImageSourceCreateWithData((__bridge CFDataRef)data, NULL);
        NSString *text = nil, *failure = nil;
        @try {
            if (source) text = readImage(source, &failure);
            else failure = @"Could not decode image";
        } @catch (NSException *exception) {
            failure = [NSString stringWithFormat:@"Apple image recognition failed: %@", exception.reason];
        } @finally {
            if (source) CFRelease(source);
        }
        NSData *utf8 = [(text ?: failure) dataUsingEncoding:NSUTF8StringEncoding];
        receive(output, utf8.bytes, utf8.length);
        return text != nil;
    }
}

typedef void (*WordSink)(void *, const uint8_t *, size_t, uint32_t, uint32_t, uint32_t, uint32_t);

API_AVAILABLE(macos(10.15))
static NSString *recognizeWords(CGImageRef image, WordSink receive, void *output) {
    NSError *error = nil;
    NSArray<VNRecognizedTextObservation *> *observations = recognizeImage(image, kCGImagePropertyOrientationUp, &error);
    if (!observations) return [NSString stringWithFormat:@"Apple Vision recognition failed: %@",
                                        error.localizedDescription ?: @"no recognition result"];
    size_t width = CGImageGetWidth(image), height = CGImageGetHeight(image);
    NSCharacterSet *space = NSCharacterSet.whitespaceAndNewlineCharacterSet;
    for (VNRecognizedTextObservation *observation in observations) {
        VNRecognizedText *candidate = [observation topCandidates:1].firstObject;
        NSString *line = candidate.string;
        NSScanner *scanner = [NSScanner scannerWithString:line ?: @""];
        scanner.charactersToBeSkipped = nil;
        while (!scanner.atEnd) {
            [scanner scanCharactersFromSet:space intoString:NULL];
            NSUInteger start = scanner.scanLocation;
            NSString *word = nil;
            if (![scanner scanUpToCharactersFromSet:space intoString:&word]) break;
            NSRange range = NSMakeRange(start, scanner.scanLocation - start);
            VNRectangleObservation *part = [candidate boundingBoxForRange:range error:&error];
            if (!part) return [NSString stringWithFormat:@"Apple Vision could not locate recognized text: %@",
                                                        error.localizedDescription ?: @"missing word bounds"];
            CGRect b = CGRectIntersection(part.boundingBox, CGRectMake(0, 0, 1, 1));
            if (CGRectIsEmpty(b) || CGRectIsNull(b)) return @"Invalid Apple Vision word bounds";
            uint32_t left = floor(CGRectGetMinX(b) * width), right = ceil(CGRectGetMaxX(b) * width);
            uint32_t top = floor((1 - CGRectGetMaxY(b)) * height), bottom = ceil((1 - CGRectGetMinY(b)) * height);
            NSData *utf8 = [word dataUsingEncoding:NSUTF8StringEncoding];
            receive(output, utf8.bytes, utf8.length, left, top, right - left, bottom - top);
        }
    }
    return nil;
}

bool off42_vision_pixels(const uint8_t *rgba, uint32_t width, uint32_t height, WordSink word, void *words,
                         void (*receiveError)(void *, const uint8_t *, size_t), void *error) {
    @autoreleasepool {
        size_t stride = width * (size_t)4;
        CGDataProviderRef provider = CGDataProviderCreateWithData(NULL, rgba, stride * height, NULL);
        CGColorSpaceRef color = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        CGImageRef image = color && provider ? CGImageCreate(width, height, 8, 32, stride, color,
            kCGBitmapByteOrder32Big | kCGImageAlphaLast, provider, NULL, false, kCGRenderingIntentDefault) : NULL;
        if (color) CGColorSpaceRelease(color);
        if (provider) CGDataProviderRelease(provider);
        NSString *failure = nil;
        @try {
            if (!image) failure = @"Could not create OCR image";
            else if (@available(macOS 10.15, *)) failure = recognizeWords(image, word, words);
            else failure = @"Apple Vision text recognition requires macOS 10.15 or later";
        } @catch (NSException *exception) {
            failure = [NSString stringWithFormat:@"Apple Vision recognition failed: %@", exception.reason];
        } @finally {
            if (image) CGImageRelease(image);
        }
        if (!failure) return true;
        NSData *utf8 = [failure dataUsingEncoding:NSUTF8StringEncoding];
        receiveError(error, utf8.bytes, utf8.length);
        return false;
    }
}
