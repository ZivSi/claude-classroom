#!/usr/bin/env python3
"""Does the Classroom thread appear in real versions of T3 Code? Linux only, as root (each try has its own network and processes, and no internet).

  python3 -I scripts/t3-matrix.py <claude-reporter> <folder for homes> <version>=<folder> ...      [--only <situation>] [--quick]

<folder> holds the server "t3", or the unpacked desktop app with "t3code" and resources/ (its AppImage, with --appimage-extract).
The versions from old to new. All situations are: upgrade, later, back, open, closed, never, starting, stops. "upgrade" goes through all of them with one home. Claude never runs here."""

import concurrent.futures, http.client, json, os, shutil, signal, socket, sqlite3, struct, subprocess, sys, time

SITUATIONS = ["open", "closed", "never", "starting", "stops"]


class T3:
    """A real server, started as its desktop app does it, and a person who uses it."""

    def __init__(self, home):
        self.home, self.t3 = home, home + "/.t3"
        self.env = {"HOME": home, "PATH": "/usr/bin:/bin", "LANG": "C.UTF-8"}
        self.server, self.count, self.token, self.port = None, 0, "", 21009

    def use(self, folder):
        self.command, self.more = [folder + "/t3"], {}
        self.is_app = not os.path.isfile(folder + "/t3")
        if self.is_app:
            self.command = [folder + "/t3code", folder + "/resources/app.asar/apps/server/dist/bin.mjs"]
            self.more = {"ELECTRON_RUN_AS_NODE": "1"}
        return self

    def start(self, wait=True):
        self.port += 1  # The app takes any that is free.
        boot = {"mode": "desktop", "noBrowser": True, "port": self.port, "t3Home": self.t3, "host": "127.0.0.1", "desktopBootstrapToken": "abcdef" * 4,
                "tailscaleServeEnabled": False, "tailscaleServePort": 443}
        with open(self.home + "/boot", "w") as file:
            json.dump(boot, file)
        new = subprocess.run(self.command + ["--version"], env={**self.env, **self.more}, capture_output=True, text=True).stdout.split()
        self.version = new[-1].lstrip("v") if new else "?"
        os.makedirs(self.t3 + "/bin", exist_ok=True)
        # The app puts it there since 0.1.
        if not self.version.startswith("0.0."):
            with open(self.t3 + "/bin/t3.new", "w") as file:
                file.write('#!/bin/sh\nexec "%s" "$@"\n' % self.command[0])
            os.chmod(self.t3 + "/bin/t3.new", 0o755)
            os.rename(self.t3 + "/bin/t3.new", self.t3 + "/bin/t3")
        fd = os.open(self.home + "/boot", os.O_RDONLY)
        os.dup2(fd, 13)
        self.server = subprocess.Popen(self.command + ["--mode", "desktop", "--bootstrap-fd", "13"], env={**self.env, **self.more}, pass_fds=[13],
                                       stdin=subprocess.DEVNULL, stdout=open(self.home + "/t3.log", "a"), stderr=subprocess.STDOUT)
        os.close(fd)
        self.token = ""
        if wait:
            # Up to 0.1.0, a request that comes a moment too early is never answered.
            until(lambda: "environmentId" in self.http("GET", "/.well-known/t3/environment", patience=0.5)[1], 60, "T3 Code does not start")

    def stop(self, how=signal.SIGTERM):
        self.server.send_signal(how)
        try:
            self.server.wait(15)
        except subprocess.TimeoutExpired:
            self.server.kill()
            self.server.wait()

    def http(self, method, path, body=None, patience=10):
        try:
            line = http.client.HTTPConnection("127.0.0.1", self.port, timeout=patience)
            head = {"content-type": "application/json", "x-t3-orchestration-protocol": "1" if self.is_old() else "2"}
            if self.token:
                head["authorization"] = "Bearer " + self.token
            line.request(method, path, body and json.dumps(body), head)
            answer = line.getresponse()
            return answer.status, answer.read().decode()
        except (OSError, http.client.HTTPException) as e:
            return 0, str(e)

    def is_old(self):
        return self.version.startswith("0.0.")

    def sign_in(self):
        if not self.token:
            scopes = [] if self.is_old() else ["--scope", "orchestration:read", "--scope", "orchestration:operate", "--scope", "preview:operate"]
            command = self.command + ["auth", "session", "issue", "--ttl", "5m", "--label", "person", "--token-only"] + scopes
            self.token = subprocess.run(command, env={**self.env, **self.more, "T3CODE_HOME": self.t3}, capture_output=True, text=True).stdout.split()[-1]

    def call(self, method, payload):
        """One call on a WebSocket, as the window does it. Returns the answer, or raises what was refused."""
        self.sign_in()
        line = socket.create_connection(("127.0.0.1", self.port), 15)
        line.sendall(("GET /ws?orchestrationProtocol=%s HTTP/1.1\r\nHost: 127.0.0.1:%d\r\nAuthorization: Bearer %s\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
                      "Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: Y2xhdWRlLWNsYXNzcm9vbQ==\r\n\r\n" % (1 if self.is_old() else 2, self.port, self.token)).encode())
        read = line.makefile("rb")
        status = read.readline()
        while read.readline().strip():
            pass
        if b" 101 " not in status:
            raise RuntimeError(status)
        text = json.dumps({"_tag": "Request", "id": "1", "tag": method, "payload": payload, "headers": []}).encode()
        line.sendall(b"\x81" + (bytes([0x80 | len(text)]) if len(text) < 126 else b"\xfe" + struct.pack(">H", len(text))) + bytes(4) + text)
        while True:
            _, size = read.read(2)
            size = struct.unpack(">H", read.read(2))[0] if size == 126 else struct.unpack(">Q", read.read(8))[0] if size == 127 else size
            message = json.loads(read.read(size) or b"{}")
            if message.get("_tag") == "Exit":
                if message["exit"]["_tag"] == "Success":
                    return message["exit"].get("value")
                raise RuntimeError(str(message["exit"])[:300])
            if message.get("_tag") == "Defect":
                raise RuntimeError(str(message)[:300])

    def do(self, kind, **members):
        self.count += 1
        now = time.strftime("%Y-%m-%dT%H:%M:%S.000Z", time.gmtime())
        command = {"type": kind, "commandId": "person-%d-%d" % (self.count, time.time_ns()), **members}
        if self.is_old():
            command["createdAt"] = now
        if kind.startswith("project.") and not self.is_old():
            self.sign_in()
            status, text = self.http("POST", "/api/projects/mutate", command)
            if status >= 300:
                raise RuntimeError("%s: %d %s" % (kind, status, text[:300]))
            return
        self.call("orchestration.dispatchCommand", command)

    def add_own(self, name):
        """A project of the person with a pinned thread and another one."""
        folder = self.home + "/" + name
        os.makedirs(folder, exist_ok=True)
        self.do("project.create", projectId=name, title=name, workspaceRoot=folder)
        for thread in [name + "-a", name + "-b"]:
            extra = {} if self.is_old() else {"createdBy": "user", "creationSource": "web"}
            self.do("thread.create", threadId=thread, projectId=name, title=thread, runtimeMode="approval-required", interactionMode="default", branch=None,
                    worktreePath=None, modelSelection={"instanceId": "claudeAgent", "model": "claude-opus-5-6"}, **extra)
        self.pin(name + "-a")

    def pin(self, thread, **more):
        try:
            self.do("thread.pin", threadId=thread, **more)
        except RuntimeError:
            return False
        return True

    def rows(self):
        """All threads and living projects, as the database of T3 Code has them."""
        new, old = [self.t3 + "/userdata/" + name for name in ["statev2.sqlite", "state.sqlite"]]
        if not self.is_old() and not os.path.exists(new) or self.is_old() and not os.path.exists(old):
            return [], []
        base = sqlite3.connect("file:%s?mode=ro" % (old if self.is_old() else new), uri=True, timeout=5)
        base.row_factory = sqlite3.Row
        if self.is_old():
            names = {"thread_id": "id", "title": "title", "project_id": "projectId", "deleted_at": "deletedAt", "archived_at": "archivedAt", "settled_override": "settledOverride",
                     "snoozed_until": "snoozedUntil", "pinned_at": "pinnedAt", "pin_order_key": "pinOrderKey"}
            threads = [{names[k]: r[k] for k in r.keys() if k in names} for r in base.execute("select * from projection_threads")]
        else:
            threads = [json.loads(r["payload_json"]) for r in base.execute("select payload_json from orchestration_v2_projection_threads")]
        table = [r[0] for r in base.execute("select name from sqlite_master where type='table'") if r[0].endswith("projection_projects")]
        projects = [r["project_id"] for t in table for r in base.execute("select * from " + t) if not dict(r).get("deleted_at")]
        base.close()
        return threads, projects

    def problem(self):
        """What is wrong with our entry, or None if exactly one is there, in its place."""
        threads, projects = self.rows()
        alive = [t for t in threads if not t.get("deletedAt")]
        ours = [t for t in alive if t["id"].startswith("classroom-")]
        if len(ours) != 1:
            return "%d threads" % len(ours)
        our = ours[0]
        for bad in ["archivedAt", "snoozedUntil"]:
            if our.get(bad):
                return bad
        if our.get("settledOverride") == "settled":
            return "settled"
        if our["title"] != "Classroom":
            return "its title is " + our["title"]
        if our["projectId"] not in projects:
            return "no project"
        if "pinnedAt" in our:
            if not our["pinnedAt"]:
                return "not pinned"
            keys = sorted((t.get("pinOrderKey") or "~", t["id"]) for t in alive if t.get("pinnedAt") and not t.get("archivedAt"))
            if keys[0][1] != our["id"]:
                return "not the first: %s" % keys
        # And what a window of T3 Code gets.
        self.sign_in()
        for path in ["/api/orchestration/shell", "/api/orchestration/snapshot"]:
            status, text = self.http("GET", path)
            # Before 0.0.29, the first one is not known, and T3 Code answers with its page.
            if status == 200 and text.startswith("{"):
                if [t["id"] for t in json.loads(text)["threads"] if t["id"].startswith("classroom-") and not t.get("deletedAt")] != [our["id"]]:
                    return "not in the list that T3 Code gives its windows"
                break
        else:
            return "no list: %s" % status
        tabs = json.dumps(self.call("preview.list", {"threadId": our["id"]}))
        return None if tabs.count("127.0.0.1:48") else "no page in its panel: " + tabs[:200]

    def ours(self):
        return next(t["id"] for t in self.rows()[0] if t["id"].startswith("classroom-") and not t.get("deletedAt"))


def until(is_done, seconds, why):
    end = time.time() + seconds
    while not is_done():
        if time.time() > end:
            raise RuntimeError(why)
        time.sleep(0.1)


class Try:
    def __init__(self, reporter, folder, name):
        self.home = folder + "/" + name
        shutil.rmtree(self.home, ignore_errors=True)
        os.makedirs(self.home)
        self.reporter, self.t3, self.name = reporter, T3(self.home), name

    def plugin(self, *what):
        # From its installed place, except for an installation.
        program = self.reporter if what[0] == "install" else self.home + "/.claude-classroom/bin/claude-reporter"
        done = subprocess.run([program, "plugin", *what], env=self.t3.env, capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=90)
        self.said = done.stdout + done.stderr
        return done.returncode

    def check(self, what, seconds=8, more=lambda: None):
        """It has to be right within this time, and to stay so."""
        start, problem = time.time(), "?"
        while time.time() - start < seconds:
            try:
                problem = self.t3.problem() or more()
            except (RuntimeError, OSError, sqlite3.Error, ValueError) as e:
                problem = "%s: %s" % (type(e).__name__, e)
            if not problem:
                break
            time.sleep(0.15)
        took = time.time() - start
        self.tell(what, problem, "%.1f s" % took)

    def tell(self, what, problem, note=""):
        print(json.dumps([self.t3.version or '-', what, problem or "", note]), flush=True)

    def install(self, wanted, what):
        code = self.plugin("install")
        self.tell(what, None if code == wanted else "ended with %d: %s" % (code, self.said[-600:]))

    def helper_stops(self):
        for pid in filter(str.isdigit, os.listdir("/proc")):
            try:
                if os.readlink("/proc/%s/exe" % pid).endswith("/claude-reporter"):
                    os.kill(int(pid), signal.SIGKILL)
            except OSError:
                pass

    def act(self, what, kind, **more):
        """The person does this, and then it is there again."""
        our = self.t3.ours()
        members = {"projectId": our} if kind.startswith("project.") else {"threadId": our}
        try:
            self.t3.do(kind, **members, **more)
        except RuntimeError as e:
            # What this version cannot do, nobody can do there.
            return self.tell(what, None, "not possible in this version: " + str(e)[:70])
        self.check(what, 12)

    def open(self):
        t3 = self.t3
        t3.start()
        self.install(0, "running at the installation: the installer is content")
        self.check("running at the installation", 3)
        our = t3.ours()
        self.install(0, "installed a second time: the installer is content")
        self.check("installed a second time", 3, lambda: None if t3.ours() == our else "another thread")
        for what, kind, more in [("archived", "thread.archive", {}), ("settled", "thread.settle", {}), ("unpinned", "thread.unpin", {}), ("deleted", "thread.delete", {})]:
            self.act(what, kind, **more)
        # As its window does it: first the threads, or all at once.
        our = t3.ours()
        self.helper_stops()
        t3.do("thread.delete", threadId=our)
        t3.do("project.delete", projectId=our)
        self.plugin("start")
        self.check("project removed without the helper", 12)
        t3.do("thread.archive", threadId=t3.ours())
        self.helper_stops()
        t3.stop()
        self.plugin("start")
        t3.start()
        self.check("archived, both restarted", 12)

    def closed(self):
        t3 = self.t3
        t3.start()
        t3.add_own("mine")
        t3.stop()
        self.install(0, "closed at the installation: the installer is content")
        t3.start()
        self.check("closed at the installation, with projects", 12)
        # What dragging it to the top does. Before 0.0.36 there were no pins.
        t3.pin("mine-b", orderKey="b")
        self.check("another one pinned above", 12)
        code = self.plugin("uninstall")
        left = [t["title"] for t in t3.rows()[0] if not t.get("deletedAt")]
        self.tell("uninstalled", None if code == 0 and sorted(left) == ["mine-a", "mine-b"] else "%d %s %s" % (code, left, self.said))
        self.install(0, "installed again: the installer is content")
        self.check("installed again after a removal", 3)
        # As the setup does it while T3 Code is closed.
        t3.stop()
        code = self.plugin("uninstall", "--leave-t3")
        t3.start()
        self.tell("removed while closed", None if code == 0 else self.said)
        self.install(0, "installed again after that: the installer is content")
        self.check("installed again after that", 3)

    def never(self):
        self.install(3, "no T3 Code yet: the installer says so")
        self.t3.start()
        self.check("never started before", 12)

    def starting(self):
        self.t3.start(wait=False)
        self.plugin("install")
        self.check("installed while it starts", 20)

    def stops(self):
        t3 = self.t3
        t3.start()
        t3.add_own("mine")
        t3.stop()
        self.plugin("install")
        for pause, how in [(0.2, signal.SIGKILL), (1.2, signal.SIGTERM), (0.0, signal.SIGKILL)]:
            t3.start()
            time.sleep(pause)
            t3.stop(how)
        t3.start(wait=False)
        time.sleep(0.7)
        t3.stop(signal.SIGKILL)
        t3.start()
        self.check("quick starts, stops and crashes", 45)

    def later(self):
        """After a while in which nobody has touched anything, the helper still has to be quick."""
        self.t3.start()
        self.plugin("install")
        time.sleep(62)
        self.act("deleted after a minute", "thread.delete")

    def back(self, folders):
        """A new one, back to an old one, which has another database, and again a new one."""
        t3 = self.t3.use(folders[0])
        t3.start()
        self.plugin("install")
        self.check("before going back", 3)
        for folder in folders[1:]:
            t3.stop()
            t3.use(folder).start()
            self.check("there and back", 25)
            self.act("there and back, archived", "thread.archive")
            self.act("there and back, deleted", "thread.delete")

    def upgrade(self, folders):
        t3 = self.t3.use(folders[0])
        t3.start()
        t3.add_own("mine")
        self.plugin("install")
        # One without a browser panel gets no thread, and the reason instead. It is there after the update.
        our = None
        if "no browser panel" in self.said:
            self.tell("the oldest one: the installer says why not", None if self.t3.problem() == "0 threads" else "there is a thread")
        else:
            self.check("the oldest one", 3)
            our = t3.ours()
        for folder in folders[1:]:
            t3.stop()
            before = t3.version
            t3.use(folder).start()
            self.check("updated from %s" % before, 25, lambda: None if our in (None, t3.ours()) else "another thread")
            our = t3.ours()


def one(reporter, folder, name, situation, folders):
    subprocess.run(["ip", "link", "set", "lo", "up"], check=True)
    trial = Try(reporter, folder, name)
    try:
        if situation in ["upgrade", "back"]:
            getattr(trial, situation)(folders)
        else:
            trial.t3.use(folders[0])
            trial.t3.version = ""
            getattr(trial, situation)()
    except Exception as e:
        where = e.__traceback__.tb_next
        while where.tb_next and where.tb_next.tb_frame.f_code.co_filename == __file__:
            where = where.tb_next
        trial.tell("%s, line %d" % (situation, where.tb_lineno), "%s: %s" % (type(e).__name__, e))
    said = trial.home + "/.claude-classroom/bin/failures.txt"
    if os.path.exists(said):
        for line in open(said):
            if line.startswith("What: "):
                print(json.dumps([trial.t3.version, "failures.txt", None, line[6:].strip()]), flush=True)


def main():
    args = sys.argv[1:]
    if args[0] == "--one":
        return one(args[1], args[2], args[3], args[4], args[5:])
    only = args.pop(args.index("--only") + 1) if "--only" in args else None
    is_quick = "--quick" in args
    reporter, homes, *versions = [a for a in args if not a.startswith("--")]
    versions = [v.split("=", 1) for v in versions]
    jobs = [("upgrade", "upgrade", [folder for _, folder in versions])] if len(versions) > 1 else []
    # Quick: about two minutes. All: about twelve.
    some = [name for name, _ in versions[::-4]]
    # An update from any of them straight to the newest.
    jobs += [("%s-newest" % name, "upgrade", [folder, versions[-1][1]]) for name, folder in versions[:-2] if not is_quick]
    jobs += [("%s-%s" % (name, s), s, [folder]) for name, folder in versions for s in SITUATIONS if not is_quick or s == "never" or s == "open" and name in some]
    old, new = [[v for v in versions if v[0].startswith("0.0.") == is_old] for is_old in [True, False]]
    if old and new and not is_quick:
        jobs += [("back", "back", [new[0][1], old[-1][1], new[-1][1]])]
    jobs[1:1] = [] if is_quick else [("%s-later" % name, "later", [folder]) for name, folder in {versions[0][0]: versions[0][1], versions[-1][0]: versions[-1][1]}.items()]
    jobs = [job for job in jobs if only in (None, job[1])]

    def run(job):
        name, situation, folders = job
        inside = [sys.executable, "-I", os.path.abspath(__file__), "--one", os.path.abspath(reporter), os.path.abspath(homes), name, situation, *map(os.path.abspath, folders)]
        # The shell stays as the first process, and takes care of those whose parent has ended.
        command = ["unshare", "-n", "-p", "-f", "--mount-proc", "--kill-child", "sh", "-c", '"$@"; exit $?', "sh", *inside]
        start = time.time()
        done = subprocess.run(command, capture_output=True, text=True)
        return name, time.time() - start, [json.loads(l) for l in done.stdout.splitlines() if l.startswith("[")], done.stderr

    start, bad = time.time(), 0
    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        for name, took, rows, errors in pool.map(run, jobs):
            print("== %s (%.0f s)%s" % (name, took, " " + errors[-500:] if errors else ""), flush=True)
            for version, what, problem, note in rows:
                bad += bool(problem)
                print("  %s %-28s %-55s %s" % ("    " if problem is None else "FAIL" if problem else "ok  ", version, what, problem or note))
    print("%d problems, %.0f s" % (bad, time.time() - start))
    sys.exit(bad > 0)


main()
