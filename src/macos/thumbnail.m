// ImageIO can subsample JPEGs during decode. Nothing escapes the worker's pool.
#import <Foundation/Foundation.h>
#import <ImageIO/ImageIO.h>

bool fs_whats_thumbnail(const uint8_t *bytes, size_t length, uint8_t *rgba,
                        size_t width, size_t height) {
    @autoreleasepool {
        NSData *data = [NSData dataWithBytes:bytes length:length];
        NSDictionary *options = @{
            (__bridge NSString *)kCGImageSourceShouldCache: @NO,
            (__bridge NSString *)kCGImageSourceCreateThumbnailFromImageAlways: @YES,
            (__bridge NSString *)kCGImageSourceCreateThumbnailWithTransform: @YES,
            (__bridge NSString *)kCGImageSourceThumbnailMaxPixelSize: @(MAX(width, height))
        };
        CFDictionaryRef params = (__bridge CFDictionaryRef)options;
        CGImageSourceRef source = CGImageSourceCreateWithData((__bridge CFDataRef)data, params);
        if (!source) return false;
        CGImageRef image = CGImageSourceCreateThumbnailAtIndex(source, 0, params);
        CFRelease(source);
        if (!image) return false;
        CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        CGContextRef context = CGBitmapContextCreate(rgba, width, height, 8,
            width * 4, space, kCGBitmapByteOrder32Big | kCGImageAlphaPremultipliedLast);
        CGColorSpaceRelease(space);
        if (context) {
            CGContextDrawImage(context, CGRectMake(0, 0, width, height), image);
            CGContextRelease(context);
        }
        CGImageRelease(image);
        return context != NULL;
    }
}
