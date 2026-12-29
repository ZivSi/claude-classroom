#!/usr/bin/env python3
"""Does the name of another computer connect it, with a real SSH server and real versions of T3 Code? Linux only, as root, in a container that is thrown away:
it makes the user "cctest", a network "ccfar" that stands for the other computer, and a line in /etc/hosts and /root/.ssh.

  python3 -I scripts/ssh-check.py <claude-reporter> <folder for homes> <folder with the server "t3"> ..."""

import http.client, json, os, shutil, signal, subprocess, sys, time

FAR, USER, PASSWORD, KEY = "10.77.0.2", "cctest", "not-Secret 7$'", "/root/.ssh/cc_test"
ASK = "import http.client as h; c = h.HTTPConnection('127.0.0.1', 3773, timeout=1); c.request('GET', '/.well-known/t3/environment'); print(c.getresponse().read())"
failed = 0


def run(*command, **more):
    return subprocess.run(command, capture_output=True, text=True, **more)


def tell(what, is_so, said=""):
    global failed
    failed += not is_so
    print("ok  " if is_so else "FAIL", what, "" if is_so else repr(said), flush=True)


def until(is_so, seconds):
    end = time.time() + seconds
    while time.time() < end:
        if is_so():
            return True
        time.sleep(0.1)
    return False


class Far:
    """The other computer: one SSH server, and T3 Code as that user."""

    def __init__(self):
        run("ip", "netns", "del", "ccfar"), run("userdel", "-rf", USER)
        for command in ["ip netns add ccfar", "ip link add ccnear type veth peer name ccfar0 netns ccfar", "ip addr add 10.77.0.1/24 dev ccnear", "ip link set ccnear up",
                        "ip -n ccfar addr add %s/24 dev ccfar0" % FAR, "ip -n ccfar link set ccfar0 up", "ip -n ccfar link set lo up", "useradd -m -s /bin/bash " + USER]:
            subprocess.run(command.split(), check=True)
        run("chpasswd", input="%s:%s" % (USER, PASSWORD), check=True)
        self.home, self.t3 = "/home/" + USER, None
        os.makedirs("/run/sshd", exist_ok=True)
        for file in [KEY, KEY + ".pub"]:
            if os.path.exists(file):
                os.remove(file)
        os.makedirs("/root/.ssh", mode=0o700, exist_ok=True)
        run("ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", KEY, check=True)
        self.ssh = subprocess.Popen(["ip", "netns", "exec", "ccfar", "/usr/sbin/sshd", "-D", "-e", "-p", "22", "-o", "UsePAM=no", "-o", "PasswordAuthentication=yes"], stderr=subprocess.DEVNULL)
        with open("/etc/hosts", "r+") as hosts:
            if "gpu-box" not in hosts.read():
                hosts.write("\n%s gpu-box\n" % FAR)
        run("ssh-keygen", "-R", FAR), run("ssh-keygen", "-R", "gpu-box")

    def keys(self, are_there):
        """With them, nobody asks for a password."""
        folder = self.home + "/.ssh"
        shutil.rmtree(folder, ignore_errors=True)
        if are_there:
            os.makedirs(folder)
            shutil.copy(KEY + ".pub", folder + "/authorized_keys")
            run("chown", "-R", USER, folder)
        with open("/root/.ssh/config", "w") as file:
            file.write("Host *\n  IdentityFile %s\n" % (KEY if are_there else "/none"))

    def start(self, program, host):
        shutil.rmtree(self.home + "/.t3", ignore_errors=True)
        boot = self.home + "/boot"
        with open(boot, "w") as file:
            json.dump({"mode": "desktop", "noBrowser": True, "port": 3773, "t3Home": self.home + "/.t3", "host": host, "desktopBootstrapToken": "abcdef" * 4,
                       "tailscaleServeEnabled": False, "tailscaleServePort": 443}, file)
        fd = os.open(boot, os.O_RDONLY)
        os.dup2(fd, 13)
        env = {"HOME": self.home, "PATH": "/usr/bin:/bin", "LANG": "C.UTF-8"}
        self.t3 = subprocess.Popen(["ip", "netns", "exec", "ccfar", "setpriv", "--reuid", USER, "--regid", USER, "--init-groups", program, "--mode", "desktop", "--bootstrap-fd", "13"],
                                   env=env, pass_fds=[13], cwd=self.home, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        os.close(fd)
        ask = lambda: "environmentId" in run("ip", "netns", "exec", "ccfar", sys.executable, "-I", "-c", ASK).stdout
        assert until(ask, 60), "T3 Code does not start"

    def stop(self):
        if self.t3:
            self.t3.send_signal(signal.SIGTERM)
            try:
                self.t3.wait(15)
            except subprocess.TimeoutExpired:
                self.t3.kill()

    def end(self):
        self.stop()
        self.ssh.terminate()
        run("ip", "netns", "del", "ccfar"), run("userdel", "-rf", USER)


class Near:
    """The helper on the computer of the person."""

    def __init__(self, reporter, home):
        shutil.rmtree(home, ignore_errors=True)
        os.makedirs(home + "/.claude-classroom/bin"), os.makedirs(home + "/.claude-classroom/plugin")
        program = home + "/.claude-classroom/bin/claude-reporter"
        shutil.copy(reporter, program)
        self.home, self.port, self.secret = home, 29117, "a1" * 32
        with open(home + "/.claude-classroom/plugin/settings.json", "w") as file:
            json.dump({"port": self.port, "secret": self.secret, "key": "b2" * 32}, file)
        self.helper = subprocess.Popen([program, "plugin", "run"], env={"HOME": home, "PATH": "/usr/bin:/bin", "CLASSROOM_REST_AFTER": "600000"}, stdin=subprocess.DEVNULL)
        assert until(lambda: self.ask("GET", "/")[0] == 200, 10), "the helper does not start"

    def ask(self, method, path, body=None):
        try:
            line = http.client.HTTPConnection("127.0.0.1", self.port, timeout=70)
            line.request(method, path, body and json.dumps(body), {"Cookie": self.cookie()})
            answer = line.getresponse()
            return answer.status, "" if path == "/events" else answer.read().decode(errors="replace")
        except OSError as e:
            return 0, str(e)

    def cookie(self):
        if not getattr(self, "known", None):
            line = http.client.HTTPConnection("127.0.0.1", self.port, timeout=5)
            line.request("GET", "/?k=" + self.secret)
            self.known = (line.getresponse().getheader("Set-Cookie") or "").split(";")[0]
        return self.known

    def link(self, text, **more):
        start = time.time()
        status, said = self.ask("POST", "/do", {"act": "link", "text": text, **more})
        self.took = time.time() - start
        return said if status in (200, 204) else "%s %s" % (status, said)

    def state(self):
        line = http.client.HTTPConnection("127.0.0.1", self.port, timeout=5)
        line.request("GET", "/events", headers={"Cookie": self.cookie()})
        answer = line.getresponse()
        while True:
            words = answer.readline().decode()
            if words.startswith("data: {"):
                line.close()
                return json.loads(words[6:])

    def computers(self):
        return self.state().get("computers", [])

    def forget(self):
        for one in self.computers():
            if not one.get("offer"):
                self.ask("POST", "/do", {"act": "unlink", "key": one["id"]})


def main():
    reporter, homes, folders = sys.argv[1], sys.argv[2], sys.argv[3:]
    far, near = Far(), Near(reporter, homes + "/near")
    try:
        time.sleep(0.5)
        far.keys(False)
        said = near.link(FAR, user="nobody-here")
        tell("an unknown user has to log in", said.startswith("Log in"), said)
        far.keys(True)
        said = near.link("cctest@gpu-box")
        tell("no T3 Code there", "no T3 Code there" in said, said)
        said = near.link("cctest@10.77.0.9")
        tell("nobody is at that address, %.0f s" % near.took, said.startswith("No computer answers"), said)
        said = near.link("no-such-computer")
        tell("nobody has that name, %.0f s" % near.took, said.startswith("No computer answers"), said)
        for folder in folders:
            version = folder.rstrip("/").split("/")[-1]
            place = "/opt/cctest"
            shutil.rmtree(place, ignore_errors=True)
            shutil.copytree(folder, place, symlinks=True)
            run("chmod", "-R", "a+rX", place)
            far.start(place + "/t3", "0.0.0.0")
            far.keys(False)
            said = near.link("gpu-box")
            tell(version + ": without a key it asks for the login", said.startswith("Log in"), said)
            said = near.link("gpu-box", user=USER, password="wrong")
            tell(version + ": a wrong password", "did not take" in said, said)
            said = near.link("gpu-box", user=USER, password=PASSWORD)
            tell(version + ": name and password, %.1f s" % near.took, said == "", said)
            is_there = lambda: [c["state"] for c in near.computers()] == ["Connected"]
            tell(version + ": it reads the chats there", until(is_there, 10), near.computers())
            near.forget()
            far.keys(True)
            for text in ["cctest@" + FAR, "cctest@gpu-box:3773", "cctest@gpu-box:22"]:
                said = near.link(text)
                tell("%s: %s, %.1f s" % (version, text, near.took), said == "" and until(is_there, 10), said)
                near.forget()
            far.stop()
            # Only through the tunnel of T3 Code.
            far.start(place + "/t3", "127.0.0.1")
            said = near.link("cctest@gpu-box")
            tell(version + ": no way there", "no way to it" in said, said)
            tunnel = subprocess.Popen(["ssh", "-o", "BatchMode=yes", "-n", "-N", "-L", "45873:127.0.0.1:3773", "cctest@gpu-box"])
            offers = lambda: [c["offer"] for c in near.computers() if c.get("offer")]
            holds = near.state
            tell(version + ": the tunnel is offered", until(lambda: holds() and offers() == ["cctest@gpu-box"], 25), near.computers())
            said = near.link("cctest@gpu-box")
            tell(version + ": through the tunnel, %.1f s" % near.took, said == "" and until(is_there, 10), said or near.computers())
            near.forget()
            tunnel.terminate(), tunnel.wait()
            far.stop()
            said = near.link("cctest@gpu-box")
            tell(version + ": T3 Code is closed", "does not run" in said, said)
        found = [name for top, _, names in os.walk(near.home) for name in names if name != "claude-reporter" and PASSWORD in open(top + "/" + name, errors="replace").read()]
        tell("the password is in no file", not found, found)
    finally:
        near.helper.kill()
        far.end()
        shutil.rmtree("/opt/cctest", ignore_errors=True)
        os.remove("/root/.ssh/config")
    sys.exit(failed > 0)


main()
