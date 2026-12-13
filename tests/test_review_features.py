"""Exercise the review-only switch and rollback without a network or Docker."""
import unittest
from unittest.mock import patch

from scripts import review_features as review


class ReviewSwitch(unittest.TestCase):
    def setUp(self):
        self.active = review.BASE
        self.switches = []
        self.failed = ''
        self.project = review.PROJECT
        self.commands = []
        mock = patch.object(review, 'remote', self.remote)
        mock.start()
        self.addCleanup(mock.stop)

    def remote(self, command, data=None, timeout=None):
        self.commands.append(command)
        if command.startswith('docker inspect'):
            self.assertTrue(command.endswith(' '+review.PROJECT))
            if 'State.Health' in command:
                return 'healthy'
            if 'NetworkMode' in command:
                return review.PROJECT+'_review'
            if 'working_dir' in command:
                return '/trial'
            if 'config_files' in command:
                return '/trial/docker-compose.review.yml'
            if 'Labels' in command:
                return self.project
            if '.Config.Image' in command:
                return self.active
            return 'sha256:0f9be6eec322'
        if command.startswith('docker image inspect'):
            return 'sha256:0f9be6eec322'
        if command.endswith('config --images'):
            return review.IMAGE
        if ' up -d ' in command:
            self.assertTrue(command.endswith('--no-deps --pull never --no-build market'))
            self.assertIn('-p '+review.PROJECT,command)
            self.active = review.IMAGE if "REVIEW_IMAGE="+review.IMAGE+" " in command else review.BASE
            self.switches.append(self.active)
        if command.startswith('docker run'):
            self.assertIn('--network none',command)
            if self.failed=='checks':
                raise RuntimeError('checks')
        if command.startswith('docker exec -i ') and self.failed=='smoke':
            raise RuntimeError('smoke')
        return ''

    def test_review(self):
        review.apply(b'fixture')
        self.assertEqual(self.switches,[review.IMAGE])

    def test_other_project(self):
        self.project='production'
        with self.assertRaises(RuntimeError):
            review.apply(b'fixture')
        self.assertFalse(self.switches)

    def test_check_failure(self):
        self.failed='checks'
        with self.assertRaisesRegex(RuntimeError,'checks'):
            review.apply(b'fixture')
        self.assertFalse(self.switches)

    def test_rollback(self):
        self.failed='smoke'
        with self.assertRaisesRegex(RuntimeError,'smoke'):
            review.apply(b'fixture')
        self.assertEqual(self.switches,[review.IMAGE,review.BASE])
