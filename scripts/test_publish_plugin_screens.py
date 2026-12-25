import contextlib
import hashlib
import io
import pathlib
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent / 'ci'))
import publish_plugin_screens as screens  # noqa: E402

A, B = 'a' * 64, 'b' * 64


def asset(content, state='uploaded'):
    return {'digest': 'sha256:' + hashlib.sha256(content).hexdigest(), 'state': state}


class FakeRelease:
    """A GitHub release that records what `gh` was asked to do to it."""

    def __init__(self, draft, assets=None, drop_uploads=False):
        self.draft, self.assets, self.drop_uploads = draft, assets or {}, drop_uploads
        self.uploaded, self.edits = [], []

    def view(self, repo, tag):
        return {'isDraft': self.draft,
                'assets': [{'name': n, **a} for n, a in self.assets.items()]}

    def gh(self, *args):
        if args[:2] == ('release', 'upload'):
            for path in map(pathlib.Path, args[3:args.index('--clobber')]):
                self.uploaded.append(path.name)
                if not self.drop_uploads:
                    self.assets[path.name] = asset(path.read_bytes())
        elif args[:2] == ('release', 'edit'):
            self.edits.append(args[5:])
            self.draft = False
        else:
            raise AssertionError(args)


class PublishTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.directory = pathlib.Path(temporary.name)
        (self.directory / A).write_bytes(b'first')
        (self.directory / B).write_bytes(b'second')

    def publish(self, release, public=True):
        with mock.patch.object(screens, 'gh', release.gh), \
                mock.patch.object(screens, 'view', release.view), \
                mock.patch.object(screens, 'is_public', return_value=public), \
                contextlib.redirect_stdout(io.StringIO()):
            screens.publish('owner/name', 'v1', self.directory)

    def test_a_draft_becomes_a_prerelease_with_every_file(self):
        release = FakeRelease(draft=True)
        self.publish(release)
        self.assertEqual(set(release.assets), {A, B})
        self.assertEqual(release.edits, [('--draft=false', '--prerelease')])

    def test_a_public_release_that_has_the_files_is_left_alone(self):
        release = FakeRelease(draft=False, assets={A: asset(b'first'), B: asset(b'second')})
        self.publish(release)
        self.assertEqual((release.uploaded, release.edits), ([], []))

    def test_only_missing_broken_or_different_files_are_uploaded(self):
        (self.directory / ('c' * 64)).write_bytes(b'third')
        release = FakeRelease(draft=False, assets={
            A: asset(b'first'), B: asset(b'second', state='starter'),
            'c' * 64: asset(b'other')})
        self.publish(release)
        self.assertEqual(release.uploaded, [B, 'c' * 64])

    def test_a_release_short_of_a_file_stays_a_draft(self):
        release = FakeRelease(draft=True, drop_uploads=True)
        with self.assertRaises(SystemExit):
            self.publish(release)
        self.assertEqual(release.edits, [])

    def test_fails_when_the_files_are_not_public(self):
        with self.assertRaises(SystemExit):
            self.publish(FakeRelease(draft=True), public=False)

    def test_fails_when_nothing_was_staged(self):
        (self.directory / A).unlink()
        (self.directory / B).unlink()
        with self.assertRaises(SystemExit):
            self.publish(FakeRelease(draft=True))


if __name__ == '__main__':
    unittest.main()
