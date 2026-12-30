#import <AppKit/AppKit.h>
#import <IOSurface/IOSurface.h>
#import <Metal/Metal.h>
#import <QuartzCore/CAMetalLayer.h>
#import <mach/mach_time.h>
#import <servers/bootstrap.h>
#import <spawn.h>
#import <sys/socket.h>
#import <sys/stat.h>
#import <sys/un.h>
#import <sys/wait.h>
#import <poll.h>
#import <unistd.h>
#import <os/lock.h>
#import <mach-o/dyld.h>

extern char **environ;

static const NSUInteger kSlotCount = 3;
static const uint64_t kProtocolVersion = 1;

static void DropReceiveRight(mach_port_t port, BOOL alsoSend) {
  if (port == MACH_PORT_NULL) return;
  if (alsoSend) mach_port_deallocate(mach_task_self(), port);
  mach_port_mod_refs(mach_task_self(), port, MACH_PORT_RIGHT_RECEIVE, -1);
}

static uint64_t NowNanos(void) {
  static mach_timebase_info_data_t info;
  static dispatch_once_t once;
  dispatch_once(&once, ^{ mach_timebase_info(&info); });
  return mach_continuous_time() * info.numer / info.denom;
}

static uint64_t Checksum(const void *bytes, size_t length) {
  const uint8_t *p = bytes;
  uint64_t hash = UINT64_C(1469598103934665603);
  for (size_t i = 0; i < length; i++) {
    hash ^= p[i];
    hash *= UINT64_C(1099511628211);
  }
  return hash;
}

static BOOL WriteAll(int fd, const void *bytes, size_t length) {
  const uint8_t *p = bytes;
  while (length) {
    ssize_t n = send(fd, p, length, 0);
    if (n < 0 && errno == EINTR) continue;
    if (n <= 0) return NO;
    p += n;
    length -= (size_t)n;
  }
  return YES;
}

static BOOL SendLine(int fd, NSString *line) {
  NSData *data = [[line stringByAppendingString:@"\n"] dataUsingEncoding:NSUTF8StringEncoding];
  return WriteAll(fd, data.bytes, data.length);
}

static NSDictionary<NSString *, NSString *> *Fields(NSString *line) {
  NSArray<NSString *> *parts = [line componentsSeparatedByString:@" "];
  NSMutableDictionary *result = [NSMutableDictionary dictionary];
  if (parts.count) result[@"_"] = parts[0];
  for (NSUInteger i = 1; i < parts.count; i++) {
    NSRange split = [parts[i] rangeOfString:@"="];
    if (split.location == NSNotFound) continue;
    result[[parts[i] substringToIndex:split.location]] = [parts[i] substringFromIndex:split.location + 1];
  }
  return result;
}

@interface LineReader : NSObject
@property(nonatomic) int fd;
@property(nonatomic) NSMutableData *buffer;
- (instancetype)initWithFD:(int)fd;
- (NSString *)nextLineWithTimeoutMS:(int)timeout;
@end

@implementation LineReader
- (instancetype)initWithFD:(int)fd {
  if ((self = [super init])) { _fd = fd; _buffer = [NSMutableData data]; }
  return self;
}
- (NSString *)takeBufferedLine {
  const uint8_t *bytes = self.buffer.bytes;
  for (NSUInteger i = 0; i < self.buffer.length; i++) {
    if (bytes[i] == '\n') {
      NSData *lineData = [self.buffer subdataWithRange:NSMakeRange(0, i)];
      [self.buffer replaceBytesInRange:NSMakeRange(0, i + 1) withBytes:NULL length:0];
      return [[NSString alloc] initWithData:lineData encoding:NSUTF8StringEncoding];
    }
  }
  return nil;
}
- (NSString *)nextLineWithTimeoutMS:(int)timeout {
  NSString *line = [self takeBufferedLine];
  if (line) return line;
  uint64_t deadline = NowNanos() + (uint64_t)MAX(timeout, 0) * 1000000;
  do {
    int remaining = (int)MAX(0, (int64_t)((deadline - MIN(deadline, NowNanos())) / 1000000));
    struct pollfd pfd = {.fd = self.fd, .events = POLLIN};
    int ready = poll(&pfd, 1, remaining);
    if (ready < 0 && errno == EINTR) continue;
    if (ready <= 0 || (pfd.revents & (POLLERR | POLLHUP | POLLNVAL))) return nil;
    uint8_t chunk[4096];
    ssize_t n = read(self.fd, chunk, sizeof(chunk));
    if (n <= 0) return nil;
    [self.buffer appendBytes:chunk length:(NSUInteger)n];
    if (self.buffer.length > 65536) return nil;
    line = [self takeBufferedLine];
    if (line) return line;
  } while (NowNanos() < deadline);
  return nil;
}
@end

static int ConfigureSocket(int fd) {
  int one = 1;
  setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &one, sizeof(one));
  return fd;
}

static int ConnectSocket(NSString *path, int timeoutMS) {
  uint64_t deadline = NowNanos() + (uint64_t)timeoutMS * 1000000;
  do {
    int fd = ConfigureSocket(socket(AF_UNIX, SOCK_STREAM, 0));
    if (fd < 0) return -1;
    struct sockaddr_un address = {0};
    address.sun_family = AF_UNIX;
    if ([path lengthOfBytesUsingEncoding:NSUTF8StringEncoding] >= sizeof(address.sun_path)) { close(fd); return -1; }
    strlcpy(address.sun_path, path.fileSystemRepresentation, sizeof(address.sun_path));
    if (connect(fd, (struct sockaddr *)&address, sizeof(address)) == 0) return fd;
    close(fd);
    usleep(10000);
  } while (NowNanos() < deadline);
  return -1;
}

static NSString *TransferServiceName(NSString *socketPath) {
  const char *bytes = socketPath.fileSystemRepresentation;
  uint64_t hash = UINT64_C(1469598103934665603);
  while (*bytes) { hash ^= (uint8_t)*bytes++; hash *= UINT64_C(1099511628211); }
  return [NSString stringWithFormat:@"kr.dimensions.t2.surface.%016llx", hash];
}

typedef struct {
  mach_msg_header_t header;
  uint64_t incarnation;
  uint64_t sequence;
  uint32_t slot;
} SurfaceRequest;

typedef struct {
  mach_msg_header_t header;
  mach_msg_body_t body;
  mach_msg_port_descriptor_t surface;
  uint64_t incarnation;
  uint64_t sequence;
  uint32_t slot;
  int32_t status;
} SurfaceReply;

static mach_port_t LookupTransferService(NSString *socketPath, int timeoutMS) {
  NSString *name = TransferServiceName(socketPath);
  uint64_t deadline = NowNanos() + (uint64_t)timeoutMS * 1000000;
  do {
    mach_port_t port = MACH_PORT_NULL;
    if (bootstrap_look_up(bootstrap_port, name.UTF8String, &port) == KERN_SUCCESS) return port;
    usleep(10000);
  } while (NowNanos() < deadline);
  return MACH_PORT_NULL;
}

static IOSurfaceRef RequestSurface(mach_port_t service, uint64_t incarnation, uint64_t sequence, uint32_t slot) {
  mach_port_t replyPort = MACH_PORT_NULL;
  if (mach_port_allocate(mach_task_self(), MACH_PORT_RIGHT_RECEIVE, &replyPort) != KERN_SUCCESS) return NULL;
  SurfaceRequest request = {0};
  request.header.msgh_bits = MACH_MSGH_BITS(MACH_MSG_TYPE_COPY_SEND, MACH_MSG_TYPE_MAKE_SEND_ONCE);
  request.header.msgh_size = sizeof(request);
  request.header.msgh_remote_port = service;
  request.header.msgh_local_port = replyPort;
  request.header.msgh_id = 0x54325251;
  request.incarnation = incarnation;
  request.sequence = sequence;
  request.slot = slot;
  kern_return_t result = mach_msg(&request.header, MACH_SEND_MSG, sizeof(request), 0, MACH_PORT_NULL, MACH_MSG_TIMEOUT_NONE, MACH_PORT_NULL);
  if (result != KERN_SUCCESS) { fprintf(stderr, "surface request send failed: %s\n", mach_error_string(result)); DropReceiveRight(replyPort, NO); return NULL; }
  struct { SurfaceReply message; mach_msg_max_trailer_t trailer; } received = {0};
  result = mach_msg(&received.message.header, MACH_RCV_MSG | MACH_RCV_TIMEOUT, 0, sizeof(received), replyPort, 1000, MACH_PORT_NULL);
  DropReceiveRight(replyPort, NO);
  SurfaceReply *reply = &received.message;
  if (result != KERN_SUCCESS || !(reply->header.msgh_bits & MACH_MSGH_BITS_COMPLEX) || reply->body.msgh_descriptor_count != 1 ||
      reply->header.msgh_id != 0x54325252 || reply->status != KERN_SUCCESS || reply->incarnation != incarnation ||
      reply->sequence != sequence || reply->slot != slot || reply->surface.name == MACH_PORT_NULL) {
    fprintf(stderr, "surface reply invalid: mach=%s bits=%x descriptors=%u id=%d status=%d inc=%llu seq=%llu slot=%u right=%u\n",
      mach_error_string(result), reply->header.msgh_bits, reply->body.msgh_descriptor_count, reply->header.msgh_id,
      reply->status, reply->incarnation, reply->sequence, reply->slot, reply->surface.name);
    if ((reply->header.msgh_bits & MACH_MSGH_BITS_COMPLEX) && reply->body.msgh_descriptor_count == 1 && reply->surface.name != MACH_PORT_NULL)
      mach_port_deallocate(mach_task_self(), reply->surface.name);
    return NULL;
  }
  IOSurfaceRef surface = IOSurfaceLookupFromMachPort(reply->surface.name);
  if (!surface) fprintf(stderr, "IOSurfaceLookupFromMachPort rejected transferred right\n");
  mach_port_deallocate(mach_task_self(), reply->surface.name);
  return surface;
}

static IOSurfaceRef CreateSurface(size_t width, size_t height) {
  // Let IOSurface align each row and size the allocation. Metal cannot import
  // a tightly packed odd-width BGRA surface on Apple silicon.
  NSDictionary *properties = @{
    (__bridge NSString *)kIOSurfaceWidth: @(width),
    (__bridge NSString *)kIOSurfaceHeight: @(height),
    (__bridge NSString *)kIOSurfaceBytesPerElement: @4,
    (__bridge NSString *)kIOSurfacePixelFormat: @((uint32_t)'BGRA'),
  };
  return IOSurfaceCreate((__bridge CFDictionaryRef)properties);
}

@interface ProbeSlot : NSObject
@property(nonatomic) IOSurfaceRef surface;
@property(nonatomic) NSUInteger index;
@property(nonatomic) BOOL busy;
@property(nonatomic) uint64_t incarnation;
@property(nonatomic) uint64_t sequence;
@property(nonatomic) uint64_t checksum;
@property(nonatomic) NSString *lastFrame;
@property(nonatomic) BOOL rightIssued;
@end

@implementation ProbeSlot
- (void)dealloc { if (_surface) CFRelease(_surface); }
@end

@interface Producer : NSObject
@property(nonatomic) int connection;
@property(nonatomic) uint64_t incarnation;
@property(nonatomic) uint64_t nextSequence;
@property(nonatomic) size_t width;
@property(nonatomic) size_t height;
@property(nonatomic) double scale;
@property(nonatomic) BOOL visible;
@property(nonatomic) BOOL running;
@property(nonatomic) uint32_t inputSeed;
@property(nonatomic) NSMutableSet<NSString *> *heldInputs;
@property(nonatomic) NSArray<ProbeSlot *> *slots;
@property(nonatomic) NSArray<ProbeSlot *> *retiredSlots;
@property(nonatomic) NSString *lastFrame;
@property(nonatomic) NSString *retiredFrame;
@property(nonatomic) mach_port_t transferPort;
@property(nonatomic) BOOL resizePending;
@property(nonatomic) size_t pendingWidth;
@property(nonatomic) size_t pendingHeight;
@property(nonatomic) double pendingScale;
@property(nonatomic) BOOL resumeAfterResize;
@property(nonatomic) uint64_t testTransferIncarnation;
@property(nonatomic) uint64_t testTransferSequence;
@property(nonatomic) NSUInteger testTransferSlot;
@property(nonatomic) IOSurfaceRef testTransferSurface;
@end

@implementation Producer
- (instancetype)initWithConnection:(int)connection {
  if ((self = [super init])) {
    _connection = connection;
    _incarnation = 1;
    _nextSequence = 1;
    _width = 320;
    _height = 180;
    _scale = 2.0;
    _visible = NO;
    _running = YES;
    _heldInputs = [NSMutableSet set];
    [self rebuildSlots];
  }
  return self;
}
- (void)rebuildSlots {
  NSMutableArray *newSlots = [NSMutableArray arrayWithCapacity:kSlotCount];
  for (NSUInteger i = 0; i < kSlotCount; i++) {
    ProbeSlot *slot = [ProbeSlot new];
    slot.index = i;
    slot.surface = CreateSurface(self.width, self.height);
    if (!slot.surface) continue;
    [newSlots addObject:slot];
  }
  self.slots = newSlots;
}
- (uint64_t)paintSlot:(ProbeSlot *)slot sequence:(uint64_t)sequence {
  IOSurfaceLock(slot.surface, 0, NULL);
  uint8_t *base = IOSurfaceGetBaseAddress(slot.surface);
  size_t row = IOSurfaceGetBytesPerRow(slot.surface);
  memset(base, 0, row * self.height);
  for (size_t y = 0; y < self.height; y++) {
    uint8_t *p = base + y * row;
    for (size_t x = 0; x < self.width; x++) {
      p[x * 4 + 0] = (uint8_t)((x * 3 + sequence * 11 + self.inputSeed) & 0xff);
      p[x * 4 + 1] = (uint8_t)((y * 5 + self.incarnation * 17) & 0xff);
      p[x * 4 + 2] = (uint8_t)(((x ^ y) + sequence * 7) & 0xff);
      p[x * 4 + 3] = 0xff;
    }
  }
  uint64_t checksum = Checksum(base, row * self.height);
  IOSurfaceUnlock(slot.surface, 0, NULL);
  return checksum;
}
- (NSString *)frameLineForSlot:(ProbeSlot *)slot sequence:(uint64_t)sequence checksum:(uint64_t)checksum width:(size_t)width {
  return [NSString stringWithFormat:@"FRAME incarnation=%llu sequence=%llu slot=%lu width=%zu height=%zu bpr=%zu scale=%.3f checksum=%016llx sent=%llu",
    self.incarnation, sequence, (unsigned long)slot.index, width, self.height,
    IOSurfaceGetBytesPerRow(slot.surface), self.scale, checksum, NowNanos()];
}
- (void)sendAvailableFrames {
  if (!self.visible) return;
  for (ProbeSlot *slot in self.slots) {
    if (slot.busy) continue;
    uint64_t sequence = self.nextSequence++;
    uint64_t checksum = [self paintSlot:slot sequence:sequence];
    NSString *line = [self frameLineForSlot:slot sequence:sequence checksum:checksum width:self.width];
    if (!SendLine(self.connection, line)) { self.running = NO; return; }
    slot.busy = YES;
    slot.incarnation = self.incarnation;
    slot.sequence = sequence;
    slot.checksum = checksum;
    slot.lastFrame = line;
    slot.rightIssued = NO;
    self.lastFrame = line;
  }
}
- (void)applyPendingResizeIfReady {
  if (!self.resizePending) return;
  for (ProbeSlot *slot in self.slots) if (slot.busy) return;
  size_t width = self.pendingWidth, height = self.pendingHeight;
  double scale = self.pendingScale;
  self.resizePending = NO;
  self.retiredSlots = self.slots;
  self.retiredFrame = self.lastFrame;
  self.width = width;
  self.height = height;
  self.scale = scale;
  self.incarnation++;
  self.nextSequence = 1;
  [self rebuildSlots];
  self.visible = self.resumeAfterResize;
  SendLine(self.connection, [NSString stringWithFormat:@"RESIZED incarnation=%llu width=%zu height=%zu scale=%.3f", self.incarnation, width, height, scale]);
}
- (void)resizeWidth:(size_t)width height:(size_t)height scale:(double)scale {
  if (width < 1 || height < 1 || width > 4096 || height > 4096 || scale < 0.5 || scale > 4.0) {
    SendLine(self.connection, @"ERROR reason=invalid_resize");
    return;
  }
  self.pendingWidth = width; self.pendingHeight = height; self.pendingScale = scale;
  self.resizePending = YES; self.resumeAfterResize = self.visible; self.visible = NO;
  [self applyPendingResizeIfReady];
}
- (void)serveSurfaceRequests {
  while (self.transferPort != MACH_PORT_NULL) {
    struct { SurfaceRequest message; mach_msg_max_trailer_t trailer; } receivedBuffer = {0};
    kern_return_t received = mach_msg(&receivedBuffer.message.header, MACH_RCV_MSG | MACH_RCV_TIMEOUT, 0, sizeof(receivedBuffer), self.transferPort, 0, MACH_PORT_NULL);
    if (received == MACH_RCV_TIMED_OUT) return;
    if (received != KERN_SUCCESS) { fprintf(stderr, "surface request receive failed: %s\n", mach_error_string(received)); return; }
    SurfaceRequest request = receivedBuffer.message;
    IOSurfaceRef surface = NULL;
    if (request.header.msgh_id == 0x54325251 && request.incarnation == self.incarnation && request.slot < self.slots.count) {
      ProbeSlot *requested = self.slots[request.slot];
      if (requested.busy && !requested.rightIssued && requested.incarnation == request.incarnation && requested.sequence == request.sequence) {
        surface = requested.surface;
        requested.rightIssued = YES;
      } else if (self.testTransferSurface && self.testTransferIncarnation == request.incarnation &&
                 self.testTransferSequence == request.sequence && self.testTransferSlot == request.slot) {
        surface = self.testTransferSurface;
        self.testTransferSurface = NULL;
      }
    }
    SurfaceReply reply = {0};
    reply.header.msgh_bits = MACH_MSGH_BITS(MACH_MSG_TYPE_MOVE_SEND_ONCE, 0);
    reply.header.msgh_size = sizeof(reply);
    reply.header.msgh_remote_port = request.header.msgh_remote_port;
    reply.header.msgh_id = 0x54325252;
    reply.incarnation = request.incarnation;
    reply.sequence = request.sequence;
    reply.slot = request.slot;
    reply.status = surface ? KERN_SUCCESS : KERN_INVALID_ARGUMENT;
    if (surface) {
      mach_port_t right = IOSurfaceCreateMachPort(surface);
      if (right == MACH_PORT_NULL) reply.status = KERN_FAILURE;
      else {
        reply.header.msgh_bits |= MACH_MSGH_BITS_COMPLEX;
        reply.body.msgh_descriptor_count = 1;
        reply.surface.name = right;
        reply.surface.disposition = MACH_MSG_TYPE_COPY_SEND;
        reply.surface.type = MACH_MSG_PORT_DESCRIPTOR;
      }
    }
    mach_msg_size_t size = surface && reply.status == KERN_SUCCESS ? sizeof(reply) : sizeof(mach_msg_header_t);
    reply.header.msgh_size = size;
    kern_return_t sent = mach_msg(&reply.header, MACH_SEND_MSG, size, 0, MACH_PORT_NULL, MACH_MSG_TIMEOUT_NONE, MACH_PORT_NULL);
    if (sent != KERN_SUCCESS) fprintf(stderr, "surface reply send failed: %s inc=%llu seq=%llu slot=%u surface=%p reply=%u\n", mach_error_string(sent), request.incarnation, request.sequence, request.slot, (void *)surface, request.header.msgh_remote_port);
    if (surface && reply.surface.name != MACH_PORT_NULL) mach_port_deallocate(mach_task_self(), reply.surface.name);
  }
}
- (void)handleLine:(NSString *)line {
  NSDictionary<NSString *, NSString *> *f = Fields(line);
  NSString *kind = f[@"_"];
  if ([kind isEqualToString:@"HELLO"]) {
    if (f[@"version"].longLongValue != kProtocolVersion) { SendLine(self.connection, @"ERROR reason=protocol"); self.running = NO; return; }
    self.visible = [f[@"visible"] boolValue];
    SendLine(self.connection, [NSString stringWithFormat:@"READY version=%llu slots=%lu incarnation=%llu", kProtocolVersion, (unsigned long)self.slots.count, self.incarnation]);
  } else if ([kind isEqualToString:@"ACK"]) {
    uint64_t inc = f[@"incarnation"].longLongValue;
    uint64_t seq = f[@"sequence"].longLongValue;
    NSUInteger index = f[@"slot"].integerValue;
    ProbeSlot *slot = index < self.slots.count ? self.slots[index] : nil;
    if (!slot || !slot.busy || slot.incarnation != inc || slot.sequence != seq) {
      SendLine(self.connection, @"ACK_REJECTED reason=ownership_mismatch");
    } else {
      slot.busy = NO;
      slot.rightIssued = NO;
      [self applyPendingResizeIfReady];
    }
  } else if ([kind isEqualToString:@"VISIBLE"]) {
    self.visible = [f[@"value"] boolValue];
    if (self.resizePending) self.resumeAfterResize = self.visible;
    if (!self.visible) [self.heldInputs removeAllObjects];
  } else if ([kind isEqualToString:@"RESIZE"]) {
    [self resizeWidth:f[@"width"].longLongValue height:f[@"height"].longLongValue scale:f[@"scale"].doubleValue];
  } else if ([kind isEqualToString:@"INPUT"]) {
    NSString *token = [NSString stringWithFormat:@"%@:%@", f[@"type"] ?: @"", f[@"code"] ?: @""];
    if ([f[@"state"] isEqualToString:@"down"]) { [self.heldInputs addObject:token]; self.inputSeed++; }
    else [self.heldInputs removeObject:token];
  } else if ([kind isEqualToString:@"RELEASE_ALL"]) {
    [self.heldInputs removeAllObjects];
  } else if ([kind isEqualToString:@"STATUS"]) {
    NSUInteger busy = 0; for (ProbeSlot *slot in self.slots) if (slot.busy) busy++;
    SendLine(self.connection, [NSString stringWithFormat:@"STATUS busy=%lu held=%lu incarnation=%llu next=%llu", (unsigned long)busy, (unsigned long)self.heldInputs.count, self.incarnation, self.nextSequence]);
  } else if ([kind isEqualToString:@"TEST_STALE"]) {
    if (self.lastFrame) SendLine(self.connection, self.lastFrame);
  } else if ([kind isEqualToString:@"TEST_OLD_INCARNATION"]) {
    if (self.retiredFrame) SendLine(self.connection, self.retiredFrame);
  } else if ([kind isEqualToString:@"TEST_BAD_METADATA"]) {
    ProbeSlot *slot = self.slots.firstObject;
    if (slot) {
      uint64_t seq = self.nextSequence;
      uint64_t sum = [self paintSlot:slot sequence:seq];
      self.testTransferIncarnation = self.incarnation; self.testTransferSequence = seq;
      self.testTransferSlot = slot.index; self.testTransferSurface = slot.surface;
      SendLine(self.connection, [self frameLineForSlot:slot sequence:seq checksum:sum width:self.width + 1]);
    }
  } else if ([kind isEqualToString:@"TEST_BAD_CHECKSUM"]) {
    ProbeSlot *slot = self.slots.firstObject;
    if (slot) {
      uint64_t seq = self.nextSequence;
      uint64_t sum = [self paintSlot:slot sequence:seq];
      self.testTransferIncarnation = self.incarnation; self.testTransferSequence = seq;
      self.testTransferSlot = slot.index; self.testTransferSurface = slot.surface;
      SendLine(self.connection, [self frameLineForSlot:slot sequence:seq checksum:sum ^ 1 width:self.width]);
    }
  } else if ([kind isEqualToString:@"REJECT"]) {
    // Rejection is terminal ownership for deliberately malformed test frames only.
  } else if ([kind isEqualToString:@"QUIT"]) {
    self.running = NO;
  }
}
- (int)run {
  LineReader *reader = [[LineReader alloc] initWithFD:self.connection];
  while (self.running) {
    struct pollfd pfd = {.fd = self.connection, .events = POLLIN};
    int result = poll(&pfd, 1, 2);
    if (result > 0 && (pfd.revents & POLLIN)) {
      NSString *line;
      while ((line = [reader nextLineWithTimeoutMS:0])) [self handleLine:line];
    }
    if (result > 0 && (pfd.revents & (POLLERR | POLLHUP | POLLNVAL))) break;
    [self serveSurfaceRequests];
    [self sendAvailableFrames];
  }
  [self.heldInputs removeAllObjects];
  close(self.connection);
  return 0;
}
@end

static int RunProducer(NSString *socketPath) {
  mach_port_t transferPort = MACH_PORT_NULL;
  NSString *transferName = TransferServiceName(socketPath);
  name_t serviceName = {0};
  strlcpy(serviceName, transferName.UTF8String, sizeof(serviceName));
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
  kern_return_t registered = mach_port_allocate(mach_task_self(), MACH_PORT_RIGHT_RECEIVE, &transferPort) == KERN_SUCCESS &&
      mach_port_insert_right(mach_task_self(), transferPort, transferPort, MACH_MSG_TYPE_MAKE_SEND) == KERN_SUCCESS
    ? bootstrap_register(bootstrap_port, serviceName, transferPort) : KERN_FAILURE;
#pragma clang diagnostic pop
  if (registered != KERN_SUCCESS) {
    if (transferPort != MACH_PORT_NULL) DropReceiveRight(transferPort, YES);
    return 19;
  }
  unlink(socketPath.fileSystemRepresentation);
  int server = ConfigureSocket(socket(AF_UNIX, SOCK_STREAM, 0));
  if (server < 0) return 20;
  struct sockaddr_un address = {0};
  address.sun_family = AF_UNIX;
  if ([socketPath lengthOfBytesUsingEncoding:NSUTF8StringEncoding] >= sizeof(address.sun_path)) { close(server); return 21; }
  strlcpy(address.sun_path, socketPath.fileSystemRepresentation, sizeof(address.sun_path));
  if (bind(server, (struct sockaddr *)&address, sizeof(address)) != 0 || chmod(socketPath.fileSystemRepresentation, 0600) != 0 || listen(server, 1) != 0) {
    close(server); unlink(socketPath.fileSystemRepresentation); return 22;
  }
  int connection = ConfigureSocket(accept(server, NULL, NULL));
  close(server);
  Producer *producer = connection < 0 ? nil : [[Producer alloc] initWithConnection:connection];
  producer.transferPort = transferPort;
  int result = producer ? [producer run] : 23;
  producer.slots = nil;
  producer.retiredSlots = nil;
  DropReceiveRight(transferPort, YES);
  unlink(socketPath.fileSystemRepresentation);
  return result;
}

@interface FramePacket : NSObject
@property(nonatomic) IOSurfaceRef surface;
@property(nonatomic) uint64_t incarnation;
@property(nonatomic) uint64_t sequence;
@property(nonatomic) NSUInteger slot;
@property(nonatomic) size_t width;
@property(nonatomic) size_t height;
@property(nonatomic) double scale;
@end
@implementation FramePacket
- (void)dealloc { if (_surface) CFRelease(_surface); }
@end

@class HostConnection;

@interface ProbeView : NSView
@property(nonatomic) id<MTLDevice> device;
@property(nonatomic) id<MTLCommandQueue> commands;
@property(nonatomic, weak) HostConnection *connection;
@property(nonatomic) NSTimer *fallbackTimer;
@property(nonatomic) NSMutableSet<NSNumber *> *keys;
@property(nonatomic) NSMutableSet<NSNumber *> *buttons;
@property(nonatomic) BOOL fallback;
- (void)presentPacket:(FramePacket *)packet;
- (void)setNativeFallback:(BOOL)enabled;
- (void)releaseLocalInput:(NSString *)reason;
@end

@interface HostConnection : NSObject
@property(nonatomic) int fd;
@property(nonatomic) dispatch_queue_t queue;
@property(nonatomic) dispatch_source_t source;
@property(nonatomic) NSMutableData *buffer;
@property(nonatomic, weak) ProbeView *view;
@property(nonatomic) uint64_t incarnation;
@property(nonatomic) uint64_t sequence;
@property(nonatomic) BOOL disconnected;
@property(nonatomic) os_unfair_lock writeLock;
@property(nonatomic) mach_port_t transferService;
- (instancetype)initWithFD:(int)fd transferService:(mach_port_t)transferService view:(ProbeView *)view;
- (void)start;
- (void)send:(NSString *)line;
- (void)setVisible:(BOOL)visible;
- (void)requestResizeForView;
- (void)disconnectToFallback;
@end

static id<MTLTexture> SurfaceTexture(id<MTLDevice> device, IOSurfaceRef surface) {
  MTLTextureDescriptor *descriptor = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatBGRA8Unorm width:IOSurfaceGetWidth(surface) height:IOSurfaceGetHeight(surface) mipmapped:NO];
  descriptor.usage = MTLTextureUsageShaderRead;
  return [device newTextureWithDescriptor:descriptor iosurface:surface plane:0];
}

@implementation ProbeView
- (CALayer *)makeBackingLayer { return [CAMetalLayer layer]; }
- (instancetype)initWithFrame:(NSRect)frame {
  if ((self = [super initWithFrame:frame])) {
    self.wantsLayer = YES;
    _device = MTLCreateSystemDefaultDevice();
    _commands = [_device newCommandQueue];
    CAMetalLayer *layer = (CAMetalLayer *)self.layer;
    layer.device = _device;
    layer.pixelFormat = MTLPixelFormatBGRA8Unorm;
    layer.framebufferOnly = NO;
    _keys = [NSMutableSet set];
    _buttons = [NSMutableSet set];
  }
  return self;
}
- (BOOL)acceptsFirstResponder { return YES; }
- (void)layout {
  [super layout];
  CGFloat scale = self.window.backingScaleFactor ?: 1;
  CAMetalLayer *layer = (CAMetalLayer *)self.layer;
  layer.contentsScale = scale;
  layer.drawableSize = CGSizeMake(MAX(1, self.bounds.size.width * scale), MAX(1, self.bounds.size.height * scale));
}
- (void)presentPacket:(FramePacket *)packet {
  if (self.fallback || !self.device) {
    [self.connection send:[NSString stringWithFormat:@"ACK incarnation=%llu sequence=%llu slot=%lu", packet.incarnation, packet.sequence, (unsigned long)packet.slot]];
    return;
  }
  id<MTLTexture> source = SurfaceTexture(self.device, packet.surface);
  id<CAMetalDrawable> drawable = [(CAMetalLayer *)self.layer nextDrawable];
  id<MTLCommandBuffer> command = [self.commands commandBuffer];
  if (!source || !drawable || !command) {
    [self.connection send:[NSString stringWithFormat:@"ACK incarnation=%llu sequence=%llu slot=%lu", packet.incarnation, packet.sequence, (unsigned long)packet.slot]];
    return;
  }
  id<MTLBlitCommandEncoder> blit = [command blitCommandEncoder];
  NSUInteger width = MIN(source.width, drawable.texture.width);
  NSUInteger height = MIN(source.height, drawable.texture.height);
  [blit copyFromTexture:source sourceSlice:0 sourceLevel:0 sourceOrigin:MTLOriginMake(0, 0, 0) sourceSize:MTLSizeMake(width, height, 1) toTexture:drawable.texture destinationSlice:0 destinationLevel:0 destinationOrigin:MTLOriginMake(0, 0, 0)];
  [blit endEncoding];
  [command presentDrawable:drawable];
  HostConnection *connection = self.connection;
  NSString *ack = [NSString stringWithFormat:@"ACK incarnation=%llu sequence=%llu slot=%lu", packet.incarnation, packet.sequence, (unsigned long)packet.slot];
  [command addCompletedHandler:^(__unused id<MTLCommandBuffer> buffer) { [connection send:ack]; }];
  [command commit];
}
- (void)drawFallback {
  if (!self.fallback || !self.device) return;
  id<CAMetalDrawable> drawable = [(CAMetalLayer *)self.layer nextDrawable];
  if (!drawable) return;
  double t = (double)(NowNanos() % UINT64_C(4000000000)) / 4000000000.0;
  MTLRenderPassDescriptor *pass = [MTLRenderPassDescriptor renderPassDescriptor];
  pass.colorAttachments[0].texture = drawable.texture;
  pass.colorAttachments[0].loadAction = MTLLoadActionClear;
  pass.colorAttachments[0].storeAction = MTLStoreActionStore;
  pass.colorAttachments[0].clearColor = MTLClearColorMake(0.08 + 0.12 * t, 0.10, 0.18 + 0.18 * (1.0 - t), 1);
  id<MTLCommandBuffer> command = [self.commands commandBuffer];
  id<MTLRenderCommandEncoder> encoder = [command renderCommandEncoderWithDescriptor:pass];
  [encoder endEncoding];
  [command presentDrawable:drawable];
  [command commit];
}
- (void)setNativeFallback:(BOOL)enabled {
  _fallback = enabled;
  [self.fallbackTimer invalidate];
  self.fallbackTimer = nil;
  if (enabled) {
    self.window.title = @"T2 Probe — native fallback";
    __weak ProbeView *weakSelf = self;
    self.fallbackTimer = [NSTimer scheduledTimerWithTimeInterval:1.0 / 30.0 repeats:YES block:^(__unused NSTimer *timer) { [weakSelf drawFallback]; }];
  }
}
- (void)sendInputType:(NSString *)type code:(NSInteger)code down:(BOOL)down {
  if (!self.connection || self.fallback) return;
  [self.connection send:[NSString stringWithFormat:@"INPUT type=%@ code=%ld state=%@", type, (long)code, down ? @"down" : @"up"]];
}
- (void)keyDown:(NSEvent *)event {
  NSNumber *code = @(event.keyCode);
  if (![self.keys containsObject:code]) { [self.keys addObject:code]; [self sendInputType:@"key" code:event.keyCode down:YES]; }
}
- (void)keyUp:(NSEvent *)event {
  NSNumber *code = @(event.keyCode);
  if ([self.keys containsObject:code]) { [self.keys removeObject:code]; [self sendInputType:@"key" code:event.keyCode down:NO]; }
}
- (void)mouseDown:(NSEvent *)event { NSNumber *n = @(event.buttonNumber); [self.buttons addObject:n]; [self sendInputType:@"button" code:event.buttonNumber down:YES]; }
- (void)mouseUp:(NSEvent *)event { NSNumber *n = @(event.buttonNumber); [self.buttons removeObject:n]; [self sendInputType:@"button" code:event.buttonNumber down:NO]; }
- (void)rightMouseDown:(NSEvent *)event { [self mouseDown:event]; }
- (void)rightMouseUp:(NSEvent *)event { [self mouseUp:event]; }
- (void)otherMouseDown:(NSEvent *)event { [self mouseDown:event]; }
- (void)otherMouseUp:(NSEvent *)event { [self mouseUp:event]; }
- (void)mouseMoved:(NSEvent *)event {
  if (self.connection && !self.fallback) [self.connection send:[NSString stringWithFormat:@"INPUT type=motion code=0 state=move x=%.2f y=%.2f", event.locationInWindow.x, event.locationInWindow.y]];
}
- (void)releaseLocalInput:(NSString *)reason {
  if (self.keys.count || self.buttons.count) [self.connection send:[NSString stringWithFormat:@"RELEASE_ALL reason=%@", reason]];
  [self.keys removeAllObjects];
  [self.buttons removeAllObjects];
}
@end

@implementation HostConnection
- (instancetype)initWithFD:(int)fd transferService:(mach_port_t)transferService view:(ProbeView *)view {
  if ((self = [super init])) {
    _fd = fd; _view = view; _buffer = [NSMutableData data]; _transferService = transferService;
    _queue = dispatch_queue_create("dimensions.t2.host", DISPATCH_QUEUE_SERIAL);
    _writeLock = OS_UNFAIR_LOCK_INIT;
  }
  return self;
}
- (void)send:(NSString *)line {
  os_unfair_lock_lock(&_writeLock);
  if (!self.disconnected) SendLine(self.fd, line);
  os_unfair_lock_unlock(&_writeLock);
}
- (void)start {
  self.source = dispatch_source_create(DISPATCH_SOURCE_TYPE_READ, (uintptr_t)self.fd, 0, self.queue);
  __weak HostConnection *weakSelf = self;
  dispatch_source_set_event_handler(self.source, ^{ [weakSelf readAvailable]; });
  dispatch_source_set_cancel_handler(self.source, ^{ HostConnection *selfRef = weakSelf; if (selfRef && selfRef.fd >= 0) { close(selfRef.fd); selfRef.fd = -1; } });
  dispatch_resume(self.source);
  [self send:@"HELLO version=1 visible=1"];
}
- (void)readAvailable {
  uint8_t bytes[4096];
  ssize_t n = read(self.fd, bytes, sizeof(bytes));
  if (n <= 0) { [self disconnectToFallback]; return; }
  [self.buffer appendBytes:bytes length:(NSUInteger)n];
  if (self.buffer.length > 65536) { [self disconnectToFallback]; return; }
  while (YES) {
    const uint8_t *p = self.buffer.bytes;
    NSUInteger newline = NSNotFound;
    for (NSUInteger i = 0; i < self.buffer.length; i++) if (p[i] == '\n') { newline = i; break; }
    if (newline == NSNotFound) break;
    NSData *lineData = [self.buffer subdataWithRange:NSMakeRange(0, newline)];
    [self.buffer replaceBytesInRange:NSMakeRange(0, newline + 1) withBytes:NULL length:0];
    NSString *line = [[NSString alloc] initWithData:lineData encoding:NSUTF8StringEncoding];
    if (line) [self handleLine:line];
  }
}
- (void)reject:(NSString *)reason fields:(NSDictionary<NSString *, NSString *> *)f {
  [self send:[NSString stringWithFormat:@"REJECT reason=%@ incarnation=%@ sequence=%@ slot=%@", reason, f[@"incarnation"] ?: @"0", f[@"sequence"] ?: @"0", f[@"slot"] ?: @"0"]];
}
- (void)handleLine:(NSString *)line {
  NSDictionary<NSString *, NSString *> *f = Fields(line);
  if (![f[@"_"] isEqualToString:@"FRAME"]) return;
  uint64_t inc = f[@"incarnation"].longLongValue;
  uint64_t seq = f[@"sequence"].longLongValue;
  NSUInteger slot = f[@"slot"].integerValue;
  size_t width = f[@"width"].longLongValue, height = f[@"height"].longLongValue;
  size_t bpr = f[@"bpr"].longLongValue;
  double scale = f[@"scale"].doubleValue;
  if (inc < self.incarnation) { [self reject:@"stale_incarnation" fields:f]; return; }
  if (inc == self.incarnation && seq <= self.sequence) { [self reject:@"stale_sequence" fields:f]; return; }
  if (inc > self.incarnation && seq != 1) { [self reject:@"incarnation_gap" fields:f]; return; }
  if (slot >= kSlotCount || width < 1 || height < 1 || width > 4096 || height > 4096 || bpr < width * 4 || scale < 0.5 || scale > 4.0) { [self reject:@"metadata" fields:f]; return; }
  IOSurfaceRef surface = RequestSurface(self.transferService, inc, seq, (uint32_t)slot);
  if (!surface) { [self reject:@"surface_right" fields:f]; return; }
  if (IOSurfaceGetWidth(surface) != width || IOSurfaceGetHeight(surface) != height || IOSurfaceGetBytesPerRow(surface) != bpr) {
    CFRelease(surface); [self reject:@"surface_metadata" fields:f]; return;
  }
  self.incarnation = inc;
  self.sequence = seq;
  FramePacket *packet = [FramePacket new];
  packet.surface = surface;
  packet.incarnation = inc; packet.sequence = seq; packet.slot = slot;
  packet.width = width; packet.height = height; packet.scale = scale;
  dispatch_async(dispatch_get_main_queue(), ^{ [self.view presentPacket:packet]; });
}
- (void)setVisible:(BOOL)visible {
  if (!visible) [self.view releaseLocalInput:@"hidden"];
  [self send:[NSString stringWithFormat:@"VISIBLE value=%d", visible]];
}
- (void)requestResizeForView {
  if (self.disconnected || !self.view.window) return;
  CGFloat scale = self.view.window.backingScaleFactor ?: 1;
  size_t width = MAX(1, llround(self.view.bounds.size.width * scale));
  size_t height = MAX(1, llround(self.view.bounds.size.height * scale));
  [self send:[NSString stringWithFormat:@"RESIZE width=%zu height=%zu scale=%.3f", width, height, scale]];
}
- (void)disconnectToFallback {
  os_unfair_lock_lock(&_writeLock);
  if (self.disconnected) { os_unfair_lock_unlock(&_writeLock); return; }
  self.disconnected = YES;
  os_unfair_lock_unlock(&_writeLock);
  if (self.source) dispatch_source_cancel(self.source);
  if (self.transferService != MACH_PORT_NULL) { mach_port_deallocate(mach_task_self(), self.transferService); self.transferService = MACH_PORT_NULL; }
  dispatch_async(dispatch_get_main_queue(), ^{ [self.view releaseLocalInput:@"disconnect"]; [self.view setNativeFallback:YES]; });
}
@end

@interface ProbeAppDelegate : NSObject <NSApplicationDelegate, NSWindowDelegate>
@property(nonatomic) NSWindow *window;
@property(nonatomic) ProbeView *view;
@property(nonatomic) HostConnection *connection;
@property(nonatomic) BOOL standaloneFallback;
@end

@implementation ProbeAppDelegate
- (void)applicationDidFinishLaunching:(NSNotification *)notification {
  (void)notification;
  self.window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 640, 360) styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable | NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable backing:NSBackingStoreBuffered defer:NO];
  self.window.delegate = self;
  self.window.title = @"T2 IOSurface host";
  self.view = [[ProbeView alloc] initWithFrame:self.window.contentView.bounds];
  self.view.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
  self.window.contentView = self.view;
  [self.window center];
  [self.window makeKeyAndOrderFront:nil];
  [self.window makeFirstResponder:self.view];
  if (self.standaloneFallback) [self.view setNativeFallback:YES];
  else { self.view.connection = self.connection; self.connection.view = self.view; [self.connection start]; [self.connection requestResizeForView]; }
  [NSApp activateIgnoringOtherApps:NO];
}
- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(NSApplication *)sender { (void)sender; return YES; }
- (void)windowDidResignKey:(NSNotification *)notification { (void)notification; [self.view releaseLocalInput:@"focus_loss"]; }
- (void)windowDidMiniaturize:(NSNotification *)notification { (void)notification; [self.connection setVisible:NO]; }
- (void)windowDidDeminiaturize:(NSNotification *)notification { (void)notification; [self.connection setVisible:YES]; }
- (void)windowDidChangeOcclusionState:(NSNotification *)notification { (void)notification; [self.connection setVisible:(self.window.occlusionState & NSWindowOcclusionStateVisible) != 0]; }
- (void)windowDidResize:(NSNotification *)notification { (void)notification; [self.connection requestResizeForView]; }
- (void)windowDidChangeBackingProperties:(NSNotification *)notification { (void)notification; [self.view setNeedsLayout:YES]; [self.connection requestResizeForView]; }
- (void)applicationWillTerminate:(NSNotification *)notification { (void)notification; [self.view releaseLocalInput:@"terminate"]; [self.connection send:@"QUIT"]; }
@end

static int RunHost(NSString *socketPath, BOOL fallback) {
  int fd = fallback ? -1 : ConnectSocket(socketPath, 3000);
  mach_port_t transferService = fallback ? MACH_PORT_NULL : LookupTransferService(socketPath, 3000);
  if (!fallback && (fd < 0 || transferService == MACH_PORT_NULL)) { if (fd >= 0) close(fd); return 30; }
  NSApplication *app = NSApplication.sharedApplication;
  app.activationPolicy = NSApplicationActivationPolicyRegular;
  ProbeAppDelegate *delegate = [ProbeAppDelegate new];
  delegate.standaloneFallback = fallback;
  if (!fallback) delegate.connection = [[HostConnection alloc] initWithFD:fd transferService:transferService view:nil];
  app.delegate = delegate;
  [app run];
  return 0;
}

static NSString *ExecutablePath(void) {
  uint32_t size = 0;
  _NSGetExecutablePath(NULL, &size);
  char *buffer = calloc(size, 1);
  _NSGetExecutablePath(buffer, &size);
  NSString *path = [[NSFileManager defaultManager] stringWithFileSystemRepresentation:buffer length:strlen(buffer)];
  free(buffer);
  return path;
}

static pid_t SpawnProducer(NSString *socketPath) {
  const char *exe = ExecutablePath().fileSystemRepresentation;
  const char *socket = socketPath.fileSystemRepresentation;
  char *const argv[] = {(char *)exe, "producer", "--socket", (char *)socket, NULL};
  pid_t pid = -1;
  if (posix_spawn(&pid, exe, NULL, NULL, argv, environ) != 0) return -1;
  return pid;
}

// Run only on untimed frames. Wait for the GPU before reading or releasing the slot.
static BOOL CheckMetalCopy(id<MTLCommandQueue> queue, IOSurfaceRef surface, uint64_t checksum) {
  id<MTLTexture> source = SurfaceTexture(queue.device, surface);
  if (!source) return NO;
  NSUInteger width = source.width, height = source.height;
  MTLTextureDescriptor *descriptor = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:source.pixelFormat width:width height:height mipmapped:NO];
  descriptor.storageMode = MTLStorageModeShared;
  id<MTLTexture> output = [queue.device newTextureWithDescriptor:descriptor];
  id<MTLCommandBuffer> command = [queue commandBuffer];
  id<MTLBlitCommandEncoder> blit = [command blitCommandEncoder];
  if (!output || !blit) return NO;
  [blit copyFromTexture:source toTexture:output];
  [blit endEncoding];
  [command commit];
  [command waitUntilCompleted];
  if (command.status != MTLCommandBufferStatusCompleted) return NO;
  NSUInteger stride = IOSurfaceGetBytesPerRow(surface);
  // The producer zeroes padding, which is not part of the texture's visible pixels.
  NSMutableData *pixels = [NSMutableData dataWithLength:stride * height];
  [output getBytes:pixels.mutableBytes bytesPerRow:stride fromRegion:MTLRegionMake2D(0, 0, width, height) mipmapLevel:0];
  if (Checksum(pixels.bytes, pixels.length) != checksum) return NO;
  printf("METAL size=%zux%zu stride=%zu completed=1 readback_equal=1\n", width, height, stride);
  return YES;
}

static BOOL ParseAndValidateFrame(NSString *line, mach_port_t transferService, uint64_t currentInc, uint64_t currentSeq, NSString **reason, NSDictionary<NSString *, NSString *> **fieldsOut, double *lookupUS, id<MTLCommandQueue> gpu) {
  NSDictionary<NSString *, NSString *> *f = Fields(line);
  if (fieldsOut) *fieldsOut = f;
  if (![f[@"_"] isEqualToString:@"FRAME"]) { if (reason) *reason = @"not_frame"; return NO; }
  uint64_t inc = f[@"incarnation"].longLongValue, seq = f[@"sequence"].longLongValue;
  size_t width = f[@"width"].longLongValue, height = f[@"height"].longLongValue, bpr = f[@"bpr"].longLongValue;
  if (inc < currentInc) { if (reason) *reason = @"stale_incarnation"; return NO; }
  if (inc == currentInc && seq <= currentSeq) { if (reason) *reason = @"stale_sequence"; return NO; }
  if (inc > currentInc && seq != 1) { if (reason) *reason = @"incarnation_gap"; return NO; }
  uint64_t started = NowNanos();
  IOSurfaceRef surface = RequestSurface(transferService, inc, seq, f[@"slot"].intValue);
  if (lookupUS) *lookupUS = (NowNanos() - started) / 1000.0;
  if (!surface) { if (reason) *reason = @"surface_lookup"; return NO; }
  BOOL metadata = IOSurfaceGetWidth(surface) == width && IOSurfaceGetHeight(surface) == height && IOSurfaceGetBytesPerRow(surface) == bpr;
  uint64_t actual = 0;
  if (metadata) {
    IOSurfaceLock(surface, kIOSurfaceLockReadOnly, NULL);
    actual = Checksum(IOSurfaceGetBaseAddress(surface), bpr * height);
    IOSurfaceUnlock(surface, kIOSurfaceLockReadOnly, NULL);
    if (gpu && !CheckMetalCopy(gpu, surface, actual)) {
      CFRelease(surface);
      if (reason) *reason = @"metal_readback";
      return NO;
    }
  }
  CFRelease(surface);
  if (!metadata) { if (reason) *reason = @"surface_metadata"; return NO; }
  uint64_t expected = 0;
  NSScanner *scanner = [NSScanner scannerWithString:f[@"checksum"] ?: @""];
  if (![scanner scanHexLongLong:&expected] || actual != expected) { if (reason) *reason = @"checksum"; return NO; }
  return YES;
}

static BOOL AwaitKind(LineReader *reader, NSString *kind, int timeout, NSString **lineOut) {
  uint64_t deadline = NowNanos() + (uint64_t)timeout * 1000000;
  while (NowNanos() < deadline) {
    NSString *line = [reader nextLineWithTimeoutMS:(int)((deadline - NowNanos()) / 1000000)];
    if (!line) return NO;
    if ([Fields(line)[@"_"] isEqualToString:kind]) { if (lineOut) *lineOut = line; return YES; }
  }
  return NO;
}

static BOOL WaitChild(pid_t pid, int timeoutMS, int *statusOut) {
  uint64_t deadline = NowNanos() + (uint64_t)timeoutMS * 1000000;
  do {
    int status = 0;
    pid_t result = waitpid(pid, &status, WNOHANG);
    if (result == pid) { if (statusOut) *statusOut = status; return YES; }
    if (result < 0) return NO;
    usleep(10000);
  } while (NowNanos() < deadline);
  return NO;
}

static int SelfTest(BOOL metal) {
  id<MTLCommandQueue> gpu = metal ? [MTLCreateSystemDefaultDevice() newCommandQueue] : nil;
  if (metal && !gpu) { fprintf(stderr, "Metal unavailable\n"); return 63; }
  char templatePath[] = "/tmp/dimensions-t2.XXXXXX";
  char *directory = mkdtemp(templatePath);
  if (!directory) return 40;
  NSString *dir = [NSString stringWithUTF8String:directory];
  NSString *socketPath = [dir stringByAppendingPathComponent:@"surface.sock"];
  pid_t producer = SpawnProducer(socketPath);
  if (producer < 0) return 41;
  int fd = ConnectSocket(socketPath, 3000);
  mach_port_t transferService = LookupTransferService(socketPath, 3000);
  if (fd < 0 || transferService == MACH_PORT_NULL) { if (fd >= 0) close(fd); kill(producer, SIGTERM); return 42; }
  LineReader *reader = [[LineReader alloc] initWithFD:fd];
  SendLine(fd, @"HELLO version=1 visible=1");
  NSString *line = nil;
  if (![[reader nextLineWithTimeoutMS:1000] hasPrefix:@"READY "]) return 43;

  NSMutableArray<NSDictionary<NSString *, NSString *> *> *held = [NSMutableArray array];
  NSMutableArray<NSNumber *> *latencies = [NSMutableArray array];
  NSMutableArray<NSNumber *> *lookups = [NSMutableArray array];
  uint64_t inc = 0, seq = 0;
  for (NSUInteger i = 0; i < kSlotCount; i++) {
    line = [reader nextLineWithTimeoutMS:1000];
    NSString *reason = nil; NSDictionary<NSString *, NSString *> *f = nil; double lookup = 0;
    if (!ParseAndValidateFrame(line, transferService, inc, seq, &reason, &f, &lookup, i == 0 ? gpu : nil)) { fprintf(stderr, "initial frame rejected: %s\n", reason.UTF8String); return 44; }
    inc = f[@"incarnation"].longLongValue; seq = f[@"sequence"].longLongValue;
    [held addObject:f]; [lookups addObject:@(lookup)];
  }
  if ([reader nextLineWithTimeoutMS:60] != nil) { fprintf(stderr, "producer exceeded bounded slots\n"); return 45; }
  NSDictionary<NSString *, NSString *> *released = held[0];
  SendLine(fd, [NSString stringWithFormat:@"ACK incarnation=%@ sequence=%llu slot=%@", released[@"incarnation"], released[@"sequence"].longLongValue + 99, released[@"slot"]]);
  if (!AwaitKind(reader, @"ACK_REJECTED", 1000, &line) || [reader nextLineWithTimeoutMS:40] != nil) { fprintf(stderr, "wrong ACK released ownership\n"); return 45; }
  SendLine(fd, [NSString stringWithFormat:@"ACK incarnation=%@ sequence=%@ slot=%@", released[@"incarnation"], released[@"sequence"], released[@"slot"]]);
  line = [reader nextLineWithTimeoutMS:1000];
  NSDictionary<NSString *, NSString *> *reuse = nil; NSString *reason = nil; double lookup = 0;
  if (!ParseAndValidateFrame(line, transferService, inc, seq, &reason, &reuse, &lookup, nil) || ![reuse[@"slot"] isEqual:released[@"slot"]]) { fprintf(stderr, "slot reused before/after wrong ownership point\n"); return 46; }
  inc = reuse[@"incarnation"].longLongValue; seq = reuse[@"sequence"].longLongValue;
  for (NSUInteger i = 1; i < held.count; i++) {
    NSDictionary<NSString *, NSString *> *f = held[i]; SendLine(fd, [NSString stringWithFormat:@"ACK incarnation=%@ sequence=%@ slot=%@", f[@"incarnation"], f[@"sequence"], f[@"slot"]]);
  }
  SendLine(fd, [NSString stringWithFormat:@"ACK incarnation=%@ sequence=%@ slot=%@", reuse[@"incarnation"], reuse[@"sequence"], reuse[@"slot"]]);

  for (NSUInteger i = 0; i < 20; i++) {
    line = [reader nextLineWithTimeoutMS:1000];
    NSDictionary<NSString *, NSString *> *f = nil; reason = nil; lookup = 0;
    if (!ParseAndValidateFrame(line, transferService, inc, seq, &reason, &f, &lookup, nil)) { fprintf(stderr, "timing frame rejected: %s\n", reason.UTF8String); return 47; }
    inc = f[@"incarnation"].longLongValue; seq = f[@"sequence"].longLongValue;
    uint64_t sent = f[@"sent"].longLongValue;
    [latencies addObject:@((NowNanos() - sent) / 1000.0)]; [lookups addObject:@(lookup)];
    SendLine(fd, [NSString stringWithFormat:@"ACK incarnation=%@ sequence=%@ slot=%@", f[@"incarnation"], f[@"sequence"], f[@"slot"]]);
  }

  SendLine(fd, @"VISIBLE value=0");
  while ((line = [reader nextLineWithTimeoutMS:30])) {
    NSDictionary<NSString *, NSString *> *f = Fields(line);
    if ([f[@"_"] isEqualToString:@"FRAME"]) {
      inc = MAX(inc, (uint64_t)f[@"incarnation"].longLongValue);
      seq = MAX(seq, (uint64_t)f[@"sequence"].longLongValue);
      SendLine(fd, [NSString stringWithFormat:@"ACK incarnation=%@ sequence=%@ slot=%@", f[@"incarnation"], f[@"sequence"], f[@"slot"]]);
    }
  }
  if ([reader nextLineWithTimeoutMS:80] != nil) { fprintf(stderr, "hidden producer did not backpressure\n"); return 48; }

  SendLine(fd, @"TEST_STALE");
  line = [reader nextLineWithTimeoutMS:1000];
  reason = nil;
  if (ParseAndValidateFrame(line, transferService, inc, seq, &reason, NULL, NULL, nil) || ![reason isEqualToString:@"stale_sequence"]) return 49;
  SendLine(fd, @"REJECT reason=stale_sequence");

  SendLine(fd, @"RESIZE width=19 height=11 scale=1.5");
  if (!AwaitKind(reader, @"RESIZED", 1000, &line)) return 50;
  SendLine(fd, @"VISIBLE value=1");
  line = [reader nextLineWithTimeoutMS:1000];
  NSDictionary<NSString *, NSString *> *resized = nil;
  if (!ParseAndValidateFrame(line, transferService, inc, seq, &reason, &resized, NULL, gpu) || resized[@"width"].longLongValue != 19 || resized[@"height"].longLongValue != 11 || fabs(resized[@"scale"].doubleValue - 1.5) > 0.001) return 51;
  inc = resized[@"incarnation"].longLongValue; seq = resized[@"sequence"].longLongValue;
  SendLine(fd, [NSString stringWithFormat:@"ACK incarnation=%@ sequence=%@ slot=%@", resized[@"incarnation"], resized[@"sequence"], resized[@"slot"]]);
  SendLine(fd, @"VISIBLE value=0");
  while ((line = [reader nextLineWithTimeoutMS:30])) {
    NSDictionary<NSString *, NSString *> *f = Fields(line);
    if ([f[@"_"] isEqualToString:@"FRAME"]) { seq = MAX(seq, (uint64_t)f[@"sequence"].longLongValue); SendLine(fd, [NSString stringWithFormat:@"ACK incarnation=%@ sequence=%@ slot=%@", f[@"incarnation"], f[@"sequence"], f[@"slot"]]); }
  }

  SendLine(fd, @"TEST_OLD_INCARNATION");
  line = [reader nextLineWithTimeoutMS:1000]; reason = nil;
  if (ParseAndValidateFrame(line, transferService, inc, seq, &reason, NULL, NULL, nil) || ![reason isEqualToString:@"stale_incarnation"]) return 52;
  SendLine(fd, @"TEST_BAD_METADATA");
  line = [reader nextLineWithTimeoutMS:1000]; reason = nil;
  if (ParseAndValidateFrame(line, transferService, inc, seq, &reason, NULL, NULL, nil) || ![reason isEqualToString:@"surface_metadata"]) return 53;
  SendLine(fd, @"TEST_BAD_CHECKSUM");
  line = [reader nextLineWithTimeoutMS:1000]; reason = nil;
  if (ParseAndValidateFrame(line, transferService, inc, seq, &reason, NULL, NULL, nil) || ![reason isEqualToString:@"checksum"]) return 54;

  SendLine(fd, @"INPUT type=key code=12 state=down");
  SendLine(fd, @"STATUS");
  if (!AwaitKind(reader, @"STATUS", 1000, &line) || Fields(line)[@"held"].integerValue != 1) return 55;
  SendLine(fd, @"RELEASE_ALL reason=focus_loss");
  SendLine(fd, @"STATUS");
  if (!AwaitKind(reader, @"STATUS", 1000, &line) || Fields(line)[@"held"].integerValue != 0) return 56;

  SendLine(fd, @"QUIT"); close(fd);
  mach_port_deallocate(mach_task_self(), transferService);
  int status = 0;
  if (!WaitChild(producer, 2000, &status) || !WIFEXITED(status) || WEXITSTATUS(status) != 0) return 57;

  NSString *socket2 = [dir stringByAppendingPathComponent:@"disconnect.sock"];
  pid_t producer2 = SpawnProducer(socket2);
  int fd2 = ConnectSocket(socket2, 3000);
  if (producer2 < 0 || fd2 < 0) return 58;
  LineReader *reader2 = [[LineReader alloc] initWithFD:fd2];
  SendLine(fd2, @"HELLO version=1 visible=1");
  [reader2 nextLineWithTimeoutMS:1000];
  [reader2 nextLineWithTimeoutMS:1000];
  SendLine(fd2, @"INPUT type=key code=13 state=down");
  close(fd2); // Consumer dies with an owned frame and pressed key.
  if (!WaitChild(producer2, 2000, &status) || !WIFEXITED(status) || WEXITSTATUS(status) != 0) return 59;

  NSString *socket3 = [dir stringByAppendingPathComponent:@"producer-crash.sock"];
  pid_t producer3 = SpawnProducer(socket3);
  int fd3 = ConnectSocket(socket3, 3000);
  if (producer3 < 0 || fd3 < 0) return 60;
  LineReader *reader3 = [[LineReader alloc] initWithFD:fd3];
  SendLine(fd3, @"HELLO version=1 visible=1");
  [reader3 nextLineWithTimeoutMS:1000];
  kill(producer3, SIGKILL);
  if (!WaitChild(producer3, 2000, &status) || !WIFSIGNALED(status)) return 61;
  BOOL producerEOF = NO;
  for (NSUInteger i = 0; i < 8; i++) if (![reader3 nextLineWithTimeoutMS:100]) { producerEOF = YES; break; }
  close(fd3);
  if (!producerEOF) return 62;

  [latencies sortUsingSelector:@selector(compare:)];
  [lookups sortUsingSelector:@selector(compare:)];
  double p50 = [latencies[latencies.count / 2] doubleValue];
  double p95 = [latencies[(latencies.count * 95 - 1) / 100] doubleValue];
  double lookupP95 = [lookups[(lookups.count * 95 - 1) / 100] doubleValue];
  printf("PASS real_iosurface=1 mach_right_handoff=1 separate_process=1 frames=%lu checksums=valid bounded_slots=%lu wrong_ack_rejected=1 stale_rejected=1 resize_scale=1 hidden_backpressure=1 input_release=1 consumer_crash_cleanup=1 producer_disconnect_detected=1\n", (unsigned long)(20 + kSlotCount + 2), (unsigned long)kSlotCount);
  printf("TIMING size=320x180 format=BGRA8 scale=2 samples=%lu start=frame_metadata_ready end=cpu_checksum_verified gpu_wait=0 handoff_us_p50=%.1f handoff_us_p95=%.1f lookup_us_p95=%.1f\n", (unsigned long)latencies.count, p50, p95, lookupP95);
  [[NSFileManager defaultManager] removeItemAtPath:dir error:nil];
  return 0;
}

static NSString *ArgumentValue(NSArray<NSString *> *args, NSString *name) {
  NSUInteger index = [args indexOfObject:name];
  return index != NSNotFound && index + 1 < args.count ? args[index + 1] : nil;
}

int main(int argc, const char *argv[]) {
  (void)argv;
  @autoreleasepool {
    signal(SIGPIPE, SIG_IGN);
    NSArray<NSString *> *args = NSProcessInfo.processInfo.arguments;
    NSString *mode = argc < 2 ? @"demo" : args[1];
    if ([mode isEqualToString:@"self-test"]) return SelfTest([args containsObject:@"--metal"]);
    if ([mode isEqualToString:@"fallback"]) return RunHost(@"", YES);
    NSString *socketPath = ArgumentValue(args, @"--socket");
    if ([mode isEqualToString:@"producer"]) return socketPath ? RunProducer(socketPath) : 2;
    if ([mode isEqualToString:@"host"]) return socketPath ? RunHost(socketPath, NO) : 2;
    if ([mode isEqualToString:@"demo"]) {
      char templatePath[] = "/tmp/dimensions-t2-demo.XXXXXX";
      char *directory = mkdtemp(templatePath);
      if (!directory) return 60;
      NSString *dir = [NSString stringWithUTF8String:directory];
      NSString *socket = [dir stringByAppendingPathComponent:@"surface.sock"];
      pid_t producer = SpawnProducer(socket);
      if (producer < 0) return 61;
      int result = RunHost(socket, NO);
      kill(producer, SIGTERM);
      waitpid(producer, NULL, 0);
      [[NSFileManager defaultManager] removeItemAtPath:dir error:nil];
      return result;
    }
    fprintf(stderr, "unknown mode\n");
    return 2;
  }
}
