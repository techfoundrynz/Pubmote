from pathlib import Path
import sys
import shutil
import subprocess
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
from prepare_slint_headers import ORIGINAL, stage_headers

class SlintHeaderTests(unittest.TestCase):
    def test_bounds_peers_in_staged_headers_without_editing_download(self):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory) / "download"
            header = source / "private/slint_models.h"
            header.parent.mkdir(parents=True)
            header.write_bytes(ORIGINAL)
            (source / "slint.h").write_bytes(b"public header")
            output = Path(directory) / "staged"
            stage_headers(source, output)
            staged = output / "private/slint_models.h"
            first = staged.read_bytes()
            self.assertIn(b"peer.expired()", first)
            self.assertLess(first.index(b"peers.erase"), first.index(b"peers.push_back"))
            self.assertEqual(header.read_bytes(), ORIGINAL)
            self.assertEqual((output / "slint.h").read_bytes(), b"public header")
            stamp = staged.stat().st_mtime_ns
            stage_headers(source, output)
            self.assertEqual(staged.stat().st_mtime_ns, stamp)
            (source / "slint.h").unlink()
            stage_headers(source, output)
            self.assertFalse((output / "slint.h").exists())
            self.assertTrue(staged.exists())

    def test_firmware_searches_the_staged_headers(self):
        hook = (Path(__file__).resolve().parents[1] / "prebuild_hook.py").read_text(encoding="utf-8")
        paths = [line for line in hook.splitlines() if "CPPPATH" in line]
        self.assertIn('env.AppendUnique(CPPPATH=[str(build_dir / "slint-headers")])', paths)
        self.assertFalse([line for line in paths if "slint_dir" in line or "slint-prebuilt" in line])

    @unittest.skipUnless(shutil.which("c++"), "requires a host C++ compiler")
    def test_expired_control_blocks_are_bounded_without_model_notifications(self):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory) / "source"
            source.joinpath("private").mkdir(parents=True)
            fixture = b"""#include <algorithm>
#include <memory>
#include <vector>
namespace private_api { using ModelPeer = std::weak_ptr<int>; }
struct Peers { std::vector<private_api::ModelPeer> peers;
""" + ORIGINAL + b"\n};\n"
            source.joinpath("private/slint_models.h").write_bytes(fixture)
            output = Path(directory) / "staged"
            stage_headers(source, output)
            program = Path(directory) / "probe.cpp"
            program.write_text(r"""#include "private/slint_models.h"
#include <cassert>
struct Count { static inline int blocks = 0; };
template<class T> struct Alloc {
    using value_type = T;
    Alloc() = default;
    template<class U> Alloc(const Alloc<U>&) {}
    T *allocate(size_t n) { ++Count::blocks; return std::allocator<T>{}.allocate(n); }
    void deallocate(T *p, size_t n) { --Count::blocks; std::allocator<T>{}.deallocate(p,n); }
};
int main() {
    {
        Peers model;
        auto active = std::allocate_shared<int>(Alloc<int>{}, 42);
        model.attach_peer(active);
        for (int i = 0; i < 10000; ++i) {
            auto temporary = std::allocate_shared<int>(Alloc<int>{}, i);
            model.attach_peer(temporary);
            temporary.reset();
            assert(Count::blocks <= 2);
        }
        assert(model.peers.front().lock() == active);
        auto another = std::allocate_shared<int>(Alloc<int>{}, 5);
        model.attach_peer(another);
        assert(model.peers.size() == 2 && Count::blocks == 2);
    }
    assert(Count::blocks == 0);
}
""", encoding="utf-8")
            binary = Path(directory) / "probe"
            subprocess.run([shutil.which("c++"), "-std=c++20", "-I", str(output), str(program), "-o", str(binary)], check=True)
            subprocess.run([str(binary)], check=True)

    def test_rejects_changed_pinned_model_header(self):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory)
            header = source / "private/slint_models.h"
            header.parent.mkdir()
            for data in [b"changed upstream", ORIGINAL + ORIGINAL]:
                header.write_bytes(data)
                with self.assertRaises(RuntimeError):
                    stage_headers(source, source / "out")

if __name__ == "__main__":
    unittest.main()
