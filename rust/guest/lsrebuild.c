// Androi's own job in iOS, after iDroid's idroid-installd (GPL-3.0). It asks LaunchServices to register the
// system apps: iOS does this during its first-boot migration, which Androi skips, so without
// it SpringBoard finds no apps and stays at the Apple logo. System apps only, as iDroid: asking
// for user apps too left lsd's rebuild waiting, with SpringBoard behind it. The scan takes minutes and holds SpringBoard, and LaunchServices
// keeps its database: DONE says a boot finished it (ios.rs removes it when it stages apps), and the
// database must still know Settings. Then it stays, and installs what Import IPA (ipa.rs) puts into
// INBOX: a folder named after the app's identifier, with the app and record.plist, what LaunchServices
// is told of it; the answer goes into a file beside it. The file .sileo there (sileo.rs) says that /var/jb came or
// went: Procursus's own uicache tells LaunchServices of its apps, on iOS 27 shelve() does. Built by build.sh on Linux.
typedef void *id;
typedef void *SEL;
typedef signed char BOOL;
extern void *dlopen(const char *, int);
extern void *dlsym(void *, const char *);
extern long write(int, const void *, unsigned long);
extern int open(const char *, int, ...);
extern int access(const char *, int);
extern int close(int);
extern int rename(const char *, const char *);
extern int unlink(const char *);
extern long read(int, void *, unsigned long);
extern int symlink(const char *, const char *);
extern long readlink(const char *, char *, unsigned long);
extern int fchmod(int, unsigned short);
extern unsigned sleep(unsigned);
extern int posix_spawn(int *, const char *, void *, void *, char *const *, char *const *);
extern int waitpid(int, int *, int);
static char **environment;
#define DONE "/private/var/db/.androi-apps-registered"
#define INBOX "/private/var/db/androi-inbox"
#define AUTO_LOCK "/private/var/db/.androi-auto-lock"

static void say(const char *s) { unsigned long n = 0; while (s[n]) n++; write(2, s, n); }

static id (*cls)(const char *);
static SEL (*sel)(const char *);
static void *send;
static id ws;
static BOOL forgot; // LaunchServices, the apps in /var/jb: a rebuild does that

static id m0(id o, const char *s) { return ((id (*)(id, SEL))send)(o, sel(s)); }
static id m1(id o, const char *s, id a) { return ((id (*)(id, SEL, id))send)(o, sel(s), a); }
static id m2(id o, const char *s, id a, id b) { return ((id (*)(id, SEL, id, id))send)(o, sel(s), a, b); }
static BOOL ask(id o, const char *s, id a) { return ((BOOL (*)(id, SEL, id))send)(o, sel(s), a); }
static id at(id list, unsigned long i) { return ((id (*)(id, SEL, unsigned long))send)(list, sel("objectAtIndex:"), i); }
static unsigned long count(id list) { return (unsigned long)m0(list, "count"); }
static id str(const char *s) { return ((id (*)(id, SEL, const char *))send)(cls("NSString"), sel("stringWithUTF8String:"), s); }
static id join(id dir, id name) { return m1(dir, "stringByAppendingPathComponent:", name); }
static id get(id d, const char *k) { return m1(d, "objectForKey:", str(k)); }
static void set(id d, const char *k, id v) { if (v) m2(d, "setObject:forKey:", v, str(k)); }
static id dictionary(void) { return m0(cls("NSMutableDictionary"), "dictionary"); }
static BOOL move(id from, id to) { return !rename((const char *)m0(from, "fileSystemRepresentation"), (const char *)m0(to, "fileSystemRepresentation")); }

/// The path of an identifier's container, made if there is none.
static id container(const char *kind, id ident) {
    BOOL existed = 0;
    id err = 0;
    id c = ((id (*)(id, SEL, id, BOOL, BOOL *, id *))send)(cls(kind), sel("containerWithIdentifier:createIfNecessary:existed:error:"), ident, 1, &existed, &err);
    return m0(m0(c, "url"), "path");
}

/// Adds to a bundle's record what only iOS knows: its data container and app groups, and its full path.
static BOOL place(id record, const char *data, id bundle) {
    id home = container(data, get(record, "CFBundleIdentifier"));
    if (!home) return 0;
    set(record, "Container", home);
    set(record, "Path", join(bundle, get(record, "Path")));
    id env = dictionary(), groups = get(get(record, "Entitlements"), "com.apple.security.application-groups"), paths = dictionary();
    set(env, "HOME", home);
    set(env, "CFFIXED_USER_HOME", home);
    set(env, "TMPDIR", join(home, str("tmp")));
    set(record, "EnvironmentVariables", env);
    if (groups && ask(groups, "isKindOfClass:", cls("NSArray"))) for (unsigned long i = 0; i < count(groups); i++) {
        id path = container("MCMSharedDataContainer", at(groups, i));
        if (path) m2(paths, "setObject:forKey:", path, at(groups, i));
    }
    if (count(paths)) {
        set(record, "GroupContainers", paths);
        set(record, "HasAppGroupContainers", ((id (*)(id, SEL, BOOL))send)(cls("NSNumber"), sel("numberWithBool:"), 1));
    }
    return 1;
}

static BOOL rebuild(void) {
    BOOL ok = ((BOOL (*)(id, SEL, BOOL, BOOL, BOOL))send)(ws, sel("_LSPrivateRebuildApplicationDatabasesForSystemApps:internal:user:"), 1, 0, 0);
    forgot |= ok;
    return ok;
}

/// Whether LaunchServices has the app, and at this path.
static BOOL known(id ident, id path) {
    if (!ask(ws, "applicationIsInstalled:", ident)) return 0;
    id at = m0(m0(m1(cls("LSApplicationProxy"), "applicationProxyForIdentifier:", ident), "bundleURL"), "path");
    return at && ask(m0(at, "stringByResolvingSymlinksInPath"), "isEqualToString:", m0(path, "stringByResolvingSymlinksInPath"));
}

static const char *install(id work, id fm) {
    id data = m1(cls("NSData"), "dataWithContentsOfFile:", join(work, str("record.plist")));
    // 1: containers that can be changed, as the paths go in.
    id record = data ? ((id (*)(id, SEL, id, unsigned long, void *, id *))send)(cls("NSPropertyListSerialization"), sel("propertyListWithData:options:format:error:"), data, 1, 0, 0) : 0;
    id name = get(record, "Path"), ident = get(record, "CFBundleIdentifier");
    if (!name || !ident) return "its record cannot be read";
    id bundle = container("MCMAppContainer", ident);
    if (!bundle) return "iOS has no container for it";
    // An older version stands aside until the new one is in its place.
    id there = m2(fm, "contentsOfDirectoryAtPath:error:", bundle, 0), old = 0;
    for (unsigned long i = 0; i < count(there); i++) if (ask(at(there, i), "hasSuffix:", str(".app"))) old = at(there, i);
    if (old) move(join(bundle, old), join(work, str("old.app")));
    if (!move(join(work, name), join(bundle, name))) {
        if (old) move(join(work, str("old.app")), join(bundle, old));
        return "iOS could not move it into its container";
    }
    if (!place(record, "MCMAppDataContainer", bundle)) return "iOS has no data container for it";
    id plugins = m0(get(record, "_LSBundlePlugins"), "allValues");
    for (unsigned long i = 0; i < count(plugins); i++) place(at(plugins, i), "MCMPluginKitPluginDataContainer", bundle);
    if (ask(ws, "registerApplicationDictionary:", record)) return "ok";
    // iOS 27 takes an app from installd only. A rebuild asks installd what is in its containers, this app too (as iDroid does).
    say("lsrebuild: registering by a rebuild\n");
    // place() put the full path in the place of `name`, which is gone.
    return rebuild() && known(ident, get(record, "Path")) ? "ok" : "iOS did not register it";
}

/// Installs what is in the inbox. One at a time, under a name of its own: an app that ends this
/// program is thrown away by the next one.
static void take(id fm) {
    id inbox = str(INBOX), work = join(inbox, str(".work"));
    m2(fm, "removeItemAtPath:error:", work, 0);
    id names = m2(fm, "contentsOfDirectoryAtPath:error:", inbox, 0);
    for (unsigned long i = 0; i < count(names); i++) {
        id name = at(names, i);
        if (ask(name, "hasPrefix:", str(".")) || ask(name, "hasSuffix:", str(".said")) || !move(join(inbox, name), work)) continue;
        const char *said = install(work, fm);
        m2(fm, "removeItemAtPath:error:", work, 0);
        // One write, one line of androk's log.
        id line = m1(m1(m1(str("lsrebuild: "), "stringByAppendingString:", name), "stringByAppendingString:", str(": ")), "stringByAppendingString:", str(said));
        say((const char *)m0(m1(line, "stringByAppendingString:", str("\n")), "UTF8String"));
        int fd = open((const char *)m0(join(inbox, m1(name, "stringByAppendingString:", str(".said"))), "fileSystemRepresentation"), 0x600 | 1, 0644); // O_CREAT | O_TRUNC | O_WRONLY
        unsigned long n = 0;
        while (said[n]) n++;
        if (fd >= 0) { write(fd, said, n); close(fd); }
    }
}

/// Runs a tool of the bootstrap. 0: it is happy.
static int run(char *const *args) {
    int pid, status = -1;
    if (!posix_spawn(&pid, args[0], 0, 0, args, environment)) waitpid(pid, &status, 0);
    return status;
}

/// The daemons of the packages in /var/jb: launchd forgets them with each start.
static void daemons(void) {
    // The bootstrap's own one sends an iPhone's identity to a server that keeps firmware signatures: here is no iPhone.
    unlink("/var/jb/Library/LaunchDaemons/us.diatr.shshd.plist");
    char *args[] = {"/var/jb/usr/bin/launchctl", "bootstrap", "system", "/var/jb/Library/LaunchDaemons", 0};
    if (!access(args[0], 0)) say(run(args) ? "lsrebuild: launchd refused daemons of /var/jb\n" : "lsrebuild: launchd knows the daemons of /var/jb\n");
}

#define UICACHE "/var/jb/usr/bin/uicache"
#define WRAPPED "#!/var/jb/usr/bin/dash\n# Androi: iOS 27 takes no app from uicache, the job in rust/guest/lsrebuild.c registers it.\n: > " INBOX "/.sileo\n"

/// iOS 27: a package's scripts call uicache, and that call has to reach this job. A package may bring the real one anew.
static void wrap(void) {
    char start[2] = {0};
    int fd = open(UICACHE, 0);
    if (fd < 0) return;
    read(fd, start, 2), close(fd);
    if (start[0] == '#') return;
    fd = open(UICACHE ".new", 0x600 | 1, 0755); // O_CREAT | O_TRUNC | O_WRONLY
    if (fd < 0) return;
    BOOL whole = write(fd, WRAPPED, sizeof WRAPPED - 1) == sizeof WRAPPED - 1;
    fchmod(fd, 0755), close(fd);
    if (whole) rename(UICACHE ".new", UICACHE);
}

#define SHELVED ".androi-jb" // beside an app that shelve() put into its container
/// iOS 27 takes apps from installd only, which reports those in its containers: the packages' apps are copied there, and
/// a rebuild registers them (as iDroid does, GPL-3.0). `apps`: what is in `folder` now.
static void shelve(id fm, id folder, id apps) {
    BOOL changed = 0;
    for (unsigned long i = 0; i < count(apps); i++) {
        id name = at(apps, i), from = join(folder, name);
        if (!ask(name, "hasSuffix:", str(".app"))) continue;
        id info = m1(cls("NSDictionary"), "dictionaryWithContentsOfFile:", join(from, str("Info.plist")));
        id ident = get(info, "CFBundleIdentifier"), exe = get(info, "CFBundleExecutable");
        if (!ident || !exe) continue;
        id bundle = container("MCMAppContainer", ident);
        if (!bundle || !container("MCMAppDataContainer", ident)) { say("lsrebuild: no container for an app of /var/jb\n"); continue; }
        id to = join(bundle, name), fresh = join(bundle, str(".new.app"));
        BOOL same = ask(ws, "applicationIsInstalled:", ident);
        id files[] = {str("Info.plist"), exe};
        for (int f = 0; f < 2; f++) same = same && ((BOOL (*)(id, SEL, id, id))send)(fm, sel("contentsEqualAtPath:andPath:"), join(from, files[f]), join(to, files[f]));
        if (!same) {
            // cp keeps the set-user-ID bit of Sileo's root helper.
            m2(fm, "removeItemAtPath:error:", fresh, 0);
            char *args[] = {"/var/jb/usr/bin/cp", "-a", (char *)m0(from, "fileSystemRepresentation"), (char *)m0(fresh, "fileSystemRepresentation"), 0};
            if (run(args)) { say("lsrebuild: an app of /var/jb could not be copied\n"); m2(fm, "removeItemAtPath:error:", fresh, 0); continue; }
            m2(fm, "removeItemAtPath:error:", to, 0);
            if (!move(fresh, to)) continue;
            int fd = open((const char *)m0(join(bundle, str(SHELVED)), "fileSystemRepresentation"), 0x200 | 1, 0644);
            if (fd >= 0) close(fd);
            changed = 1;
        }
        // Sileo's root helper only serves the program that this link leads to.
        const char *link = (const char *)m0(join(str("/Applications"), name), "fileSystemRepresentation");
        char old[8];
        if (readlink(link, old, sizeof old) > 0) unlink(link), symlink((const char *)m0(to, "fileSystemRepresentation"), link);
    }
    id all = m0(ws, "allInstalledApplications");
    for (unsigned long i = 0; i < count(all); i++) {
        id path = m0(m0(at(all, i), "bundleURL"), "path"), home = m0(path, "stringByDeletingLastPathComponent");
        if (!path || access((const char *)m0(join(home, str(SHELVED)), "fileSystemRepresentation"), 0)) continue;
        if (!access((const char *)m0(join(folder, m0(path, "lastPathComponent")), "fileSystemRepresentation"), 0)) continue;
        m2(fm, "removeItemAtPath:error:", path, 0);
        m2(fm, "removeItemAtPath:error:", join(home, str(SHELVED)), 0);
        changed = 1;
    }
    if (changed) say(rebuild() ? "lsrebuild: apps of /var/jb registered by a rebuild\n" : "lsrebuild: iOS did not register the apps of /var/jb\n");
}

/// Whether this iOS takes apps from installd only.
static BOOL installd_only(void) {
    id version = get(m1(cls("NSDictionary"), "dictionaryWithContentsOfFile:", str("/System/Library/CoreServices/SystemVersion.plist")), "ProductVersion");
    return version && ((int (*)(id, SEL))send)(version, sel("intValue")) >= 27;
}

/// The apps in /var/jb, which the bootstrap or a package put there, are made known; those that went with it are forgotten.
static void sileo(id fm) {
    id folder = str("/var/jb/Applications"), apps = m2(fm, "contentsOfDirectoryAtPath:error:", folder, 0);
    if (installd_only()) { wrap(); shelve(fm, folder, apps); return; }
    for (unsigned long i = 0; i < count(apps); i++) {
        if (!ask(at(apps, i), "hasSuffix:", str(".app"))) continue;
        char *args[] = {UICACHE, "-p", (char *)m0(join(folder, at(apps, i)), "fileSystemRepresentation"), 0};
        say(run(args) ? "lsrebuild: uicache failed for " : "lsrebuild: registered "), say(args[2]), say("\n");
    }
    if (!access("/var/jb", 0)) return;
    id all = m0(ws, "allInstalledApplications");
    for (unsigned long i = 0; i < count(all); i++) {
        id url = m0(at(all, i), "bundleURL"), path = m0(url, "path");
        if (ask(path, "hasPrefix:", str("/var/jb/")) || ask(path, "hasPrefix:", str("/private/var/jb/"))) ask(ws, "unregisterApplication:", url);
    }
}

/// Auto-Lock begins at 5 minutes: the phone's screen stays on for as long as iOS's does. Settings changes it as on any iPhone.
static void auto_lock(void) {
    dlopen("/System/Library/PrivateFrameworks/ManagedConfiguration.framework/ManagedConfiguration", 2);
    id shared = m0(cls("MCProfileConnection"), "sharedConnection");
    if (!shared) return;
    m2(shared, "setValue:forSetting:", ((id (*)(id, SEL, int))send)(cls("NSNumber"), sel("numberWithInt:"), 300), str("maxInactivity"));
    int fd = open(AUTO_LOCK, 0x200 | 1, 0644); // O_CREAT | O_WRONLY
    if (fd >= 0) close(fd);
}

int main(int argc, char **argv, char **envp) {
    environment = envp;
    void *objc = dlopen("/usr/lib/libobjc.A.dylib", 2);
    dlopen("/System/Library/Frameworks/CoreServices.framework/CoreServices", 2);
    dlopen("/System/Library/PrivateFrameworks/MobileContainerManager.framework/MobileContainerManager", 2);
    if (!objc) { say("lsrebuild: no libobjc\n"); return 1; }
    cls = (id (*)(const char *))dlsym(objc, "objc_getClass");
    sel = (SEL (*)(const char *))dlsym(objc, "sel_registerName");
    send = dlsym(objc, "objc_msgSend");
    void *(*push)(void) = (void *(*)(void))dlsym(objc, "objc_autoreleasePoolPush");
    void (*pop)(void *) = (void (*)(void *))dlsym(objc, "objc_autoreleasePoolPop");
    if (!cls || !sel || !send || !push || !pop || !cls("LSApplicationWorkspace")) { say("lsrebuild: no LSApplicationWorkspace\n"); return 1; }
    void *pool = push();
    ws = m0(cls("LSApplicationWorkspace"), "defaultWorkspace");
    id fm = m0(cls("NSFileManager"), "defaultManager");
    if (access(DONE, 0) == 0 && ask(ws, "applicationIsInstalled:", str("com.apple.Preferences"))) {
        say("lsrebuild: apps known from an earlier boot\n");
    } else {
        BOOL ok = rebuild();
        say(ok ? "lsrebuild: system apps registered\n" : "lsrebuild: rebuild failed\n");
        if (ok) { int fd = open(DONE, 0x200 | 1, 0644); if (fd >= 0) close(fd); } // O_CREAT | O_WRONLY
    }
    take(fm);
    if (access(AUTO_LOCK, 0)) auto_lock();
    daemons();
    pop(pool);
    for (;; sleep(1)) {
        int ipa = !unlink(INBOX "/.new"), jb = !unlink(INBOX "/.sileo");
        if (!ipa && !jb && !forgot) continue;
        pool = push();
        if (ipa) take(fm);
        if (jb || forgot) sileo(fm);
        forgot = 0;
        pop(pool);
    }
}
