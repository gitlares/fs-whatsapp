// The socket is private to this user. Verify the other end is this very build,
// then identify the app that directly launched the relay, never clientInfo.
#import <Foundation/Foundation.h>
#import <Security/Security.h>
#import <libproc.h>
#import <sys/un.h>
#import <sys/socket.h>
#import <unistd.h>

static NSDictionary *identity(NSDictionary *attributes, bool launcher) {
    SecCodeRef code = NULL;
    if (SecCodeCopyGuestWithAttributes(NULL, (__bridge CFDictionaryRef)attributes,
                                       kSecCSDefaultFlags, &code)) return nil;
    CFDictionaryRef info = NULL;
    SecRequirementRef requirement = NULL;
    if (launcher && SecRequirementCreateWithString(CFSTR("anchor apple generic"),
                                                   kSecCSDefaultFlags, &requirement)) {
        CFRelease(code);
        return nil;
    }
    if (!SecCodeCheckValidity(code, kSecCSDefaultFlags, requirement))
        SecCodeCopySigningInformation(code, kSecCSSigningInformation, &info);
    if (requirement) CFRelease(requirement);
    CFRelease(code);
    return CFBridgingRelease(info);
}

bool fs_mcp_peer(int fd, char *out, size_t capacity) {
    @autoreleasepool {
        audit_token_t token;
        socklen_t size = sizeof(token);
        uid_t uid;
        gid_t gid;
        if (getpeereid(fd, &uid, &gid) || uid != geteuid() ||
            getsockopt(fd, SOL_LOCAL, LOCAL_PEERTOKEN, &token, &size) ||
            size != sizeof(token)) return false;
        NSData *audit = [NSData dataWithBytes:&token length:sizeof(token)];
        NSDictionary *peer = identity(@{(__bridge id)kSecGuestAttributeAudit:audit}, false);
        NSDictionary *own = identity(@{(__bridge id)kSecGuestAttributePid:@(getpid())}, false);
        id hash = (__bridge id)kSecCodeInfoUnique;
        if (![peer[hash] isEqual:own[hash]]) return false;
        if (!out) return true;
        pid_t pid;
        size = sizeof(pid);
        struct proc_bsdinfo info;
        if (getsockopt(fd, SOL_LOCAL, LOCAL_PEERPID, &pid, &size) ||
            proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &info, sizeof(info)) != sizeof(info) ||
            info.pbi_ppid <= 1 || info.pbi_uid != uid) return false;
        NSDictionary *parent = identity(@{(__bridge id)kSecGuestAttributePid:@(info.pbi_ppid)}, true);
        NSString *team = parent[(__bridge id)kSecCodeInfoTeamIdentifier];
        NSString *identifier = parent[(__bridge id)kSecCodeInfoIdentifier];
        if (!team.length || !identifier.length) return false;
        NSString *key = [NSString stringWithFormat:@"%@/%@", team, identifier];
        return [key getCString:out maxLength:capacity encoding:NSUTF8StringEncoding];
    }
}
