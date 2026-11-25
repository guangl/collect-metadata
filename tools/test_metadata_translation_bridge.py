import datetime
import json
import sqlite3
import tempfile
import threading
import unittest
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing, nullcontext
from http.server import ThreadingHTTPServer
from pathlib import Path
from types import SimpleNamespace
from urllib.error import HTTPError
from urllib.request import Request, urlopen

from metadata_translation_bridge import Bridge, Client, handler, make_title_backend


class SharedTranslationTest(unittest.TestCase):
    def test_private_title_request_uses_fixed_prompt(self):
        calls = []

        class Backend:
            def _assemble_messages(self, *args, **kwargs):
                return [{'role': 'system', 'content': 'Subtitle prompt'},
                        {'role': 'user', 'content': args[0][0]}]

            def translate_batch(self, texts, source, target):
                messages = self._assemble_messages(texts, source, target)
                calls.append(self._build_request(messages, 600))
                return SimpleNamespace(success=True, translated_lines=['{"title":"[K1]岁出道"}'])

            def _build_request(self, messages, max_tokens):
                return {'messages': messages, 'max_tokens': max_tokens}

        with tempfile.TemporaryDirectory() as directory:
            request = {'kind': 'title', 'target_language': 'zh', 'texts': ['[K1]歳デビュー']}
            path = Path(directory)
            public = Bridge(Backend(), path / 'public.db', None)
            private = Bridge(Backend(), path / 'private.db', None, title_backend=make_title_backend(Backend))
            self.assertEqual(public.translate(request)[0], 403)
            self.assertEqual(private.translate({**request, 'texts': request['texts'] * 2})[0], 400)
            self.assertEqual(private.translate(request), (200, {'translations': ['{"title":"[K1]岁出道"}']}))
            prompt = calls[0]['messages'][0]['content']
            self.assertIn('各出现一次', prompt)
            self.assertIn('{"title":"中文标题"}', prompt)
            self.assertIn('本次必须依次包含：[K1]', prompt)
            self.assertEqual(calls[0]['messages'][1]['content'], '[K1]歳デビュー')
            self.assertEqual(calls[0]['response_format'], {'type': 'json_object'})
            self.assertEqual(private.translate({'target_language': 'zh', 'texts': ['あらすじ']})[0], 200)
            self.assertEqual(calls[1]['messages'][0]['content'], 'Subtitle prompt')
            self.assertNotIn('response_format', calls[1])

    def test_authentication_concurrency_and_usage(self):
        allow_completion = threading.Event()
        both_active = threading.Event()
        ready = threading.Barrier(2, action=both_active.set, timeout=5)

        class Backend:
            def translate_batch(self, texts, source, target):
                ready.wait()
                if not allow_completion.wait(5):
                    raise TimeoutError('Translation test did not release the provider')
                return SimpleNamespace(success=True, translated_lines=texts)

        with tempfile.TemporaryDirectory() as directory:
            clients = []
            for name in ('collect', 'private'):
                bridge = Bridge(Backend(), Path(directory) / f'{name}.db', None)
                self.assertTrue(bridge.reserve(100))
                app = SimpleNamespace(app_context=nullcontext)
                clients.append(Client(f'Bearer {name}'.encode(), bridge, app))

            with ThreadingHTTPServer(('127.0.0.1', 0), handler(clients)) as server:
                worker = threading.Thread(target=server.serve_forever, daemon=True)
                worker.start()
                url = f'http://127.0.0.1:{server.server_port}/translate'

                def translate(token, *texts):
                    request = Request(url, json.dumps({'target_language': 'zh', 'texts': texts}).encode(),
                                      {'Authorization': f'Bearer {token}', 'Content-Type': 'application/json'})
                    try:
                        with urlopen(request, timeout=6) as response:
                            return response.status, json.load(response)
                    except HTTPError as error:
                        with error:
                            return error.code, json.load(error)

                try:
                    self.assertEqual(translate('invalid', 'Denied')[0], 401)
                    with ThreadPoolExecutor(max_workers=2) as executor:
                        collect = executor.submit(translate, 'collect', 'Collect')
                        private = executor.submit(translate, 'private', 'Private', 'Synopsis')
                        try:
                            self.assertTrue(both_active.wait(5), 'Both clients must reach the provider concurrently')
                            self.assertEqual(translate('collect', 'Busy')[0], 503)
                        finally:
                            allow_completion.set()
                        self.assertEqual(collect.result(), (200, {'translations': ['Collect']}))
                        self.assertEqual(private.result(), (200, {'translations': ['Private', 'Synopsis']}))
                finally:
                    server.shutdown()
                    worker.join()

            for client, expected in zip(clients, (101, 102)):
                with closing(sqlite3.connect(client.bridge.budget_path)) as db:
                    self.assertEqual(db.execute('SELECT SUM(used) FROM budget').fetchone()[0], expected)


if __name__ == '__main__':
    unittest.main()
