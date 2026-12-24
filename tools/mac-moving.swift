// A file with a moving picture (a bar that goes across), made by the Mac itself: tools/mac-look.py
import AVFoundation; import CoreGraphics
let u = URL(fileURLWithPath: CommandLine.arguments[1]); try? FileManager.default.removeItem(at: u)
let w = try! AVAssetWriter(outputURL: u, fileType: .mp4)
let i = AVAssetWriterInput(mediaType: .video, outputSettings: [AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: 640, AVVideoHeightKey: 360])
let a = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: i, sourcePixelBufferAttributes: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA, kCVPixelBufferWidthKey as String: 640, kCVPixelBufferHeightKey as String: 360])
w.add(i); w.startWriting(); w.startSession(atSourceTime: .zero)
for f in 0..<150 { while !i.isReadyForMoreMediaData { usleep(1000) }
  var pb: CVPixelBuffer?; CVPixelBufferPoolCreatePixelBuffer(nil, a.pixelBufferPool!, &pb); let b = pb!; CVPixelBufferLockBaseAddress(b, [])
  let p = CVPixelBufferGetBaseAddress(b)!.assumingMemoryBound(to: UInt8.self), r = CVPixelBufferGetBytesPerRow(b)
  for y in 0..<360 { for x in 0..<640 { let o = y * r + x * 4; let on = abs(x - f * 4) < 40; p[o] = on ? 255 : 40; p[o+1] = on ? 255 : UInt8(y / 2); p[o+2] = on ? 0 : 90; p[o+3] = 255 } }
  CVPixelBufferUnlockBaseAddress(b, []); a.append(b, withPresentationTime: CMTime(value: CMTimeValue(f), timescale: 30)) }
i.markAsFinished(); let s = DispatchSemaphore(value: 0); w.finishWriting { s.signal() }; s.wait(); print("moving.mp4:", w.status.rawValue)
