// Owned by a single decoder thread. Never hold a sample while waiting for the UI.
#import <AVFoundation/AVFoundation.h>
#import <Accelerate/Accelerate.h>
#import <Metal/Metal.h>
#import <mach/mach.h>

uint64_t fs_physical_footprint(void) {
    task_vm_info_data_t info = {0};
    mach_msg_type_number_t count = TASK_VM_INFO_COUNT;
    if (task_info(mach_task_self(), TASK_VM_INFO, (task_info_t)&info, &count) != KERN_SUCCESS ||
        count < TASK_VM_INFO_REV1_COUNT) return 0;
    return info.phys_footprint;
}

@interface FSVideoReader : NSObject
@property(nonatomic, strong) AVAssetReader *reader;
@property(nonatomic, strong) AVAssetReaderTrackOutput *output;
@end
@implementation FSVideoReader
@end

// Synchronous access is confined to the background decoder of a local MP4.
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
void *fs_video_open(const char *path, size_t length, int32_t trackID, int64_t start) {
    @autoreleasepool {
        @try {
            NSString *name = [NSFileManager.defaultManager
                stringWithFileSystemRepresentation:path length:length];
            AVURLAsset *asset = [AVURLAsset URLAssetWithURL:[NSURL fileURLWithPath:name]
                options:@{AVURLAssetReferenceRestrictionsKey: @(AVAssetReferenceRestrictionForbidAll)}];
            AVAssetTrack *track = [asset trackWithTrackID:trackID];
            if (![track.mediaType isEqual:AVMediaTypeVideo]) return NULL;
            FSVideoReader *state = [FSVideoReader new];
            state.reader = [[AVAssetReader alloc] initWithAsset:asset error:NULL];
            state.output = [[AVAssetReaderTrackOutput alloc] initWithTrack:track
                outputSettings:@{(id)kCVPixelBufferPixelFormatTypeKey: @(kCVPixelFormatType_32BGRA),
                                 (id)kCVPixelBufferMetalCompatibilityKey: @YES,
                                 (id)kCVPixelBufferIOSurfacePropertiesKey: @{}}];
            state.output.alwaysCopiesSampleData = NO;
            if (![state.reader canAddOutput:state.output]) return NULL;
            [state.reader addOutput:state.output];
            state.reader.timeRange = CMTimeRangeMake(CMTimeMake(start, 1000000000), kCMTimePositiveInfinity);
            if (![state.reader startReading]) return NULL;
            return (__bridge_retained void *)state;
        } @catch (NSException *exception) {
            return NULL;
        }
    }
}

// Scale directly into egui's upload buffer, respecting the decoder's row padding.
bool fs_video_convert(CVPixelBufferRef pixels, uint8_t *rgba, size_t w, size_t h) {
    if (!pixels || CVPixelBufferGetPixelFormatType(pixels) != kCVPixelFormatType_32BGRA ||
        CVPixelBufferLockBaseAddress(pixels, kCVPixelBufferLock_ReadOnly) != kCVReturnSuccess)
        return false;
    vImage_Buffer src = { CVPixelBufferGetBaseAddress(pixels), CVPixelBufferGetHeight(pixels),
                          CVPixelBufferGetWidth(pixels), CVPixelBufferGetBytesPerRow(pixels) };
    vImage_Buffer dst = { rgba, h, w, w * 4 };
    vImage_Error error = kvImageNoError;
    if (src.width != w || src.height != h) {
        error = vImageScale_ARGB8888(&src, &dst, NULL, kvImageNoFlags);
        src = dst;
    }
    const uint8_t order[] = {2, 1, 0, 3};
    if (!error) error = vImagePermuteChannels_ARGB8888(&src, &dst, order, kvImageNoFlags);
    CVPixelBufferUnlockBaseAddress(pixels, kCVPixelBufferLock_ReadOnly);
    return error == kvImageNoError;
}

int fs_video_next(void *handle, CVPixelBufferRef *out, int64_t *time) {
    @autoreleasepool {
        FSVideoReader *state = (__bridge FSVideoReader *)handle;
        @try {
            CMSampleBufferRef sample = [state.output copyNextSampleBuffer];
            if (!sample) return state.reader.status == AVAssetReaderStatusCompleted ? 0 : -1;
            CMTime pts = CMSampleBufferGetPresentationTimeStamp(sample);
            CVPixelBufferRef pixels = CMSampleBufferGetImageBuffer(sample);
            bool ok = CMTIME_IS_NUMERIC(pts) && pixels &&
                CVPixelBufferGetPixelFormatType(pixels) == kCVPixelFormatType_32BGRA;
            if (ok) *out = CVPixelBufferRetain(pixels);
            CFRelease(sample);
            if (!ok) return -1;
            *time = CMTimeConvertScale(pts, 1000000000, kCMTimeRoundingMethod_RoundTowardZero).value;
            return 1;
        } @catch (NSException *exception) {
            return -1;
        }
    }
}
#pragma clang diagnostic pop

void fs_video_close(void *handle) {
    @autoreleasepool {
        FSVideoReader *state = CFBridgingRelease(handle);
        [state.reader cancelReading];
    }
}

// A view of the decoder's storage. The wgpu drop callback holds the pixel
// buffer until the GPU is done so AVFoundation cannot recycle it early.
void *fs_video_texture(CVPixelBufferRef pixels, void *device) {
    @autoreleasepool {
        IOSurfaceRef surface = CVPixelBufferGetIOSurface(pixels);
        if (!surface) return NULL;
        @try {
            MTLTextureDescriptor *desc = [MTLTextureDescriptor
                texture2DDescriptorWithPixelFormat:MTLPixelFormatBGRA8Unorm
                width:CVPixelBufferGetWidth(pixels) height:CVPixelBufferGetHeight(pixels)
                mipmapped:NO];
            desc.usage = MTLTextureUsageShaderRead;
            desc.storageMode = MTLStorageModeShared;
            id<MTLTexture> texture = [(__bridge id<MTLDevice>)device
                newTextureWithDescriptor:desc iosurface:surface plane:0];
            return (__bridge_retained void *)texture;
        } @catch (NSException *exception) {
            return NULL;
        }
    }
}
