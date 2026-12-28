#import <Foundation/Foundation.h>
#import <ImageIO/ImageIO.h>

// Worker only. ImageIO receives a memory buffer and never a repository URL.
bool ilmek_imageio(const uint8_t *input, size_t length, size_t limit,
                   uint8_t *out, size_t capacity, size_t *width, size_t *height) {
    @autoreleasepool {
        NSData *data = [NSData dataWithBytes:input length:length];
        CGImageSourceRef source = CGImageSourceCreateWithData((__bridge CFDataRef)data, NULL);
        if (!source) return false;
        NSString *type = (__bridge NSString *)CGImageSourceGetType(source);
        if (![type isEqualToString:@"public.heic"] && ![type isEqualToString:@"public.heif"] &&
            ![type isEqualToString:@"public.avif"] && ![type isEqualToString:@"public.heics"]) {
            CFRelease(source);
            return false;
        }
        NSDictionary *props = CFBridgingRelease(CGImageSourceCopyPropertiesAtIndex(source, 0, NULL));
        size_t w = [props[(__bridge NSString *)kCGImagePropertyPixelWidth] unsignedIntegerValue];
        size_t h = [props[(__bridge NSString *)kCGImagePropertyPixelHeight] unsignedIntegerValue];
        if (!w || !h || w > 16384 || h > 16384 || w * h > limit / 4) {
            CFRelease(source);
            return false;
        }
        NSDictionary *options = @{
            (__bridge NSString *)kCGImageSourceCreateThumbnailFromImageAlways: @YES,
            (__bridge NSString *)kCGImageSourceCreateThumbnailWithTransform: @YES,
            (__bridge NSString *)kCGImageSourceThumbnailMaxPixelSize: @2048
        };
        CGImageRef image = CGImageSourceCreateThumbnailAtIndex(source, 0, (__bridge CFDictionaryRef)options);
        CFRelease(source);
        if (!image) return false;
        w = CGImageGetWidth(image);
        h = CGImageGetHeight(image);
        if (!w || !h || w > 2048 || h > 2048 || w * h > capacity / 4) {
            CGImageRelease(image);
            return false;
        }
        CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        if (!space) {
            CGImageRelease(image);
            return false;
        }
        CGContextRef ctx = CGBitmapContextCreate(out, w, h, 8, w * 4, space,
            kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big);
        CGColorSpaceRelease(space);
        if (!ctx) {
            CGImageRelease(image);
            return false;
        }
        CGContextSetBlendMode(ctx, kCGBlendModeCopy);
        CGContextDrawImage(ctx, CGRectMake(0, 0, w, h), image);
        CGContextRelease(ctx);
        CGImageRelease(image);
        *width = w;
        *height = h;
        return true;
    }
}
