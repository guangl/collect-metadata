from contextlib import nullcontext
from io import BytesIO
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from types import SimpleNamespace
from unittest import TestCase, main
from unittest.mock import Mock, patch
from xml.etree import ElementTree as ET

from PIL import Image, PngImagePlugin

from javlibrarian import localize, scrape
from javlibrarian.fc2 import FC2_MARKET, parse_fc2
from javlibrarian.intake import intake_tags, prepare
from javlibrarian.nfo import build_nfo
from javlibrarian.publisher import fetch_publisher
from javlibrarian.sources import JAVBUS, JAVDB, R18


OFFICIAL = 'https://ideapocket.com/works/detail/idpc032'
RETAILER = 'https://www.dmm.co.jp/digital/videoa/-/detail/=/cid=idpc00032/'
PAGE = '''
<h2 class="p-workPage__title">FIRST IMPRESSION 197 青春のタイトル</h2>
<p class="p-workPage__text">最初の文章。次の文章。</p>
<div class="p-workPage__table">
  <div class="th">女優</div><a href="https://ideapocket.com/actress/detail/42">演者</a>
  <div class="th">発売日</div><a>2026年11月10日</a>
  <div class="th">シリーズ</div><a>FIRST IMPRESSION</a>
  <div class="th">レーベル</div><a>ティッシュ</a>
  <div class="th">品番</div><p><span>DVD</span>IDPC032</p>
  <div class="th">収録時間</div><p><span>DVD</span>150分</p>
</div>
<div class="p-workPage__side">
  <a href="https://www.dmm.co.jp/digital/videoa/-/detail/=/cid=idpc00032/tracking">Digital</a>
</div>
'''
FC2_CODE = 'FC2-PPV-1234567'
FC2_PAGE = '''
<script type="application/ld+json">
{"@type":"Product","productID":"1234567","name":"FC2-PPV-1234567 Example",
 "description":"Original summary.","image":{"url":"https://storage.contents.fc2.com/cover.jpg"}}
</script>
<div class="items_article_softDevice"><p>上架时间 : 2026/09/12</p></div>
<div class="items_article_softDevice"><p>商品ID : FC2 PPV 1234567</p></div>
<p class="items_article_info">44:02</p>
<div class="items_article_MainitemThumb"><span><img src="//contents-thumbnail2.fc2.com/cover-preview.jpg"></span></div>
<a data-article-seller-name>Example seller</a>
<a data-article-tag>Example genre</a>
<a href="//contents-thumbnail2.fc2.com/sample.jpg" data-image-slideshow="sample-images">1</a>
'''


class FakeFetcher:
    def __init__(self, pages):
        self.pages = pages

    def get(self, url, **kwargs):
        return (200, self.pages[url]) if url in self.pages else (403, None)


class PrivateMetadataTest(TestCase):
    def test_fc2_uses_verified_official_listing_and_short_javdb_number(self):
        url = f'{FC2_MARKET}/article/1234567/'
        detail = f'{JAVDB}/v/matching?locale=zh'
        fetcher = FakeFetcher({
            f'{url}?lang=ja': FC2_PAGE,
            f'{JAVDB}/search?q=1234567&f=all&locale=zh': '''
                <a href="/v/other"><strong>FC2-12345678</strong></a>
                <a class="box" href="/v/matching"><strong>FC2-1234567</strong></a>
            ''',
            detail: '''
                <h2 class="title"><strong>FC2-1234567</strong>
                <strong class="current-title">中文标题</strong>
                <span class="origin-title">Catalog title</span></h2>
            ''',
        })
        data = scrape.collect_metadata(fetcher, FC2_CODE)
        self.assertEqual(data['source'], 'fc2+javdb')
        self.assertEqual(data['website'], url)
        self.assertEqual((data['code'], data['title'], data['title_cn']), (FC2_CODE, 'Example', '中文标题'))
        self.assertEqual((data['studio'], data['runtime'], data['digital_release']),
                         ('Example seller', 44, '2026-09-12'))
        self.assertEqual(data['cover'], 'https://storage.contents.fc2.com/cover.jpg')
        self.assertEqual(data['cover_preview'], 'https://contents-thumbnail2.fc2.com/cover-preview.jpg')
        self.assertEqual(data['samples'], ['https://contents-thumbnail2.fc2.com/sample.jpg'])
        self.assertIsNone(parse_fc2(FC2_PAGE.replace('"1234567"', '"1234568"'), FC2_CODE))
        localized_page = FC2_PAGE.replace('"Original summary."', 'null')
        localized_page += '<meta name="description" content="Original &amp; verified.">'
        self.assertEqual(parse_fc2(localized_page, FC2_CODE)['plot'], 'Original & verified.')
        self.assertNotIn('plot', parse_fc2(localized_page.replace('Original &amp; verified.', FC2_CODE), FC2_CODE))
        fetcher.pages[detail] = fetcher.pages[detail].replace('FC2-1234567', 'FC2-1234568')
        self.assertEqual(scrape.collect_metadata(fetcher, FC2_CODE)['source'], 'fc2')

    def test_fc2_replaces_the_notice_with_the_official_preview_and_skips_notice_samples(self):
        # Small brightness grid with the observed warning image fingerprint.
        pixels = bytes.fromhex(
            '5b73434a444243403da5d7aeb9522490811e7ba26671472e32915c373253524643347'
            'e6639364d51595c58301f332e58605e6c5524232f286b66626c59402e2a26413c3c3e353927'
        )
        notice, valid = BytesIO(), BytesIO()
        png_info = PngImagePlugin.PngInfo()
        png_info.add_text('Test padding', 'x' * 1024)
        Image.frombytes('L', (9, 8), pixels).save(notice, 'PNG', pnginfo=png_info)
        Image.new('RGB', (320, 320), 'navy').save(valid, 'JPEG')
        primary = 'https://storage.contents.fc2.com/cover.jpg'
        preview = 'https://contents-thumbnail2.fc2.com/cover-preview.jpg'
        sample = 'https://contents-thumbnail2.fc2.com/sample.jpg'
        website = f'{FC2_MARKET}/article/1234567/'
        fetcher = Mock(wraps=FakeFetcher({primary: notice.getvalue(), preview: valid.getvalue(), sample: valid.getvalue()}))
        data = {'source': 'fc2', 'website': website, 'cover': primary, 'cover_preview': preview,
                'samples': [primary, sample]}
        with TemporaryDirectory() as temp, patch('javlibrarian.fc2.MIN_IMAGE_EDGE', 1):
            folder = Path(temp)
            images = scrape._write_artwork(folder, fetcher, FC2_CODE, data)
            self.assertEqual((folder / 'fanart.jpg').read_bytes(), valid.getvalue())
            self.assertEqual((folder / 'landscape.jpg').read_bytes(), valid.getvalue())
            self.assertIn('poster(crop)', images)
            self.assertEqual([p.name for p in (folder / 'Samples').iterdir()], ['sample2.jpg'])
            self.assertTrue(all(call.kwargs.get('referer') == website for call in fetcher.get.call_args_list))

    def test_fc2_parts_share_catalog_but_keep_individual_files_and_runtimes(self):
        with TemporaryDirectory() as temp:
            folder = Path(temp, 'site.com@FC2-1234567')
            folder.mkdir()
            names = ['FC2-1234567-A.mp4', 'FC2-PPV-1234567B.mkv', 'FC2-1234567-C.mp4']
            for name in names:
                (folder / name).write_bytes(name.encode())
            (folder / 'FC2-1234567-C.zh.srt').write_bytes(b'subtitles')
            target = prepare(folder, names)
            self.assertEqual(target.name, FC2_CODE)
            self.assertEqual((target / f'{FC2_CODE}-part3.zh.srt').read_bytes(), b'subtitles')
            for index, suffix in enumerate(('mp4', 'mkv', 'mp4'), 1):
                self.assertEqual((target / f'{FC2_CODE}-part{index}.{suffix}').read_bytes(),
                                 names[index - 1].encode())
            catalog = {'code': FC2_CODE, 'title': 'Example', 'runtime': 44, 'source': 'fc2',
                       'website': f'{FC2_MARKET}/article/1234567/'}
            with (
                patch.object(scrape, 'collect_metadata', return_value=catalog) as collect,
                patch.object(scrape, 'probe_video', side_effect=[
                    {'minutes': 3, 'duration_seconds': 200}, {'minutes': 4, 'duration_seconds': 260},
                    {'minutes': 5, 'duration_seconds': 320},
                ]),
            ):
                result, _ = scrape.scrape_one(target, Mock(), SimpleNamespace(force=False))
            self.assertEqual(result, 'OK')
            collect.assert_called_once()
            for index, minutes in enumerate((3, 4, 5), 1):
                nfo = ET.parse(target / f'{FC2_CODE}-part{index}.nfo')
                self.assertEqual(nfo.findtext('num'), FC2_CODE)
                self.assertEqual(nfo.findtext('runtime'), str(minutes))
                self.assertNotIn('中文字幕', [tag.text for tag in nfo.findall('tag')])
            summary = ET.parse(target / 'movie.nfo')
            self.assertEqual(summary.findtext('runtime'), '13')
            self.assertIsNone(summary.find('fileinfo'))

    def test_fc2_defers_incomplete_or_duplicate_parts_and_keeps_single_c_subtitle_tag(self):
        with TemporaryDirectory() as temp:
            folder = Path(temp, FC2_CODE)
            folder.mkdir()
            first = folder / f'{FC2_CODE}-A.mp4'
            first.touch()
            with self.assertRaisesRegex(ValueError, 'Place all FC2 parts'):
                prepare(folder, [first.name])
            for suffix in ('-C.mp4', '-part1.mkv'):
                second = folder / f'{FC2_CODE}{suffix}'
                second.touch()
                with self.assertRaisesRegex(ValueError, 'consecutive and unique'):
                    prepare(folder, [first.name, second.name])
                self.assertEqual(set(folder.iterdir()), {first, second})
                second.unlink()
            first.unlink()
            attached = folder / f'{FC2_CODE}C.mp4'
            attached.touch()
            with self.assertRaisesRegex(ValueError, 'Place all FC2 parts'):
                prepare(folder, [attached.name])
            attached.unlink()
            single = folder / f'{FC2_CODE}-C.mp4'
            single.touch()
            prepare(folder, [single.name])
            self.assertEqual(intake_tags(folder / f'{FC2_CODE}.mp4'), ['中文字幕'])

    def test_incoming_video_and_generated_sidecar_use_catalog_number(self):
        with TemporaryDirectory() as temp:
            source = Path(temp, 's169bbs.com@SNOS-384-UC_[4K].MKV')
            source.write_bytes(b'video')
            stat = source.stat()
            folder = prepare(source)
            video = folder / 'SNOS-384.mkv'
            self.assertEqual(folder.name, 'SNOS-384')
            self.assertEqual(video.stat().st_ino, stat.st_ino)
            self.assertEqual(intake_tags(video), ['无码破解', '中文字幕'])
            catalog = {'code': 'SNOS-384', 'title': 'Test', 'source': 'publisher'}
            with (
                patch.object(scrape, 'collect_metadata', return_value=catalog),
                patch.object(scrape, 'probe_video', return_value={'width': 3840, 'height': 2160}),
            ):
                result, _ = scrape.scrape_one(folder, Mock(), SimpleNamespace(force=False))
            self.assertEqual(result, 'OK')
            self.assertEqual({p.name for p in folder.iterdir()}, {
                'SNOS-384.mkv', 'SNOS-384.nfo', 'movie.nfo',
            })
            nfo = ET.parse(folder / 'SNOS-384.nfo')
            self.assertEqual(nfo.findtext('num'), 'SNOS-384')
            self.assertEqual({e.text for e in nfo.findall('tag')}, {'无码破解', '中文字幕', '4K', 'SNOS'})

    def test_incoming_folder_renames_video_and_matching_subtitles(self):
        with TemporaryDirectory() as temp:
            folder = Path(temp, 'site.com@IDPC-032_[4K]')
            folder.mkdir()
            video = folder / 'some label.mkv'
            video.write_bytes(b'video')
            video.with_suffix('.zh.srt').write_bytes(b'subtitles')
            target = prepare(folder, [video.name])
            self.assertEqual(target.name, 'IDPC-032')
            self.assertEqual((target / 'IDPC-032.mkv').read_bytes(), b'video')
            self.assertEqual((target / 'IDPC-032.zh.srt').read_bytes(), b'subtitles')

    def test_collisions_and_multi_video_folders_keep_the_incoming_paths(self):
        with TemporaryDirectory() as temp:
            root = Path(temp)
            left = root / 'site.com@SNOS-384_[4K].mkv'
            right = root / 'SNOS-384.mp4'
            left.touch()
            right.touch()
            with self.assertRaises(FileExistsError):
                prepare(left)
            self.assertEqual(set(root.iterdir()), {left, right})
            folder = root / 'IDPC-032_[4K]'
            folder.mkdir()
            names = ['part1.mkv', 'part2.mkv']
            for name in names:
                (folder / name).touch()
            with self.assertRaises(ValueError):
                prepare(folder, names)
            self.assertEqual(sorted(p.name for p in folder.iterdir()), names)

    def test_catalog_chinese_wins_per_field_and_short_tags_skip_the_model(self):
        search = f'{JAVDB}/search?q=IDPC-032&f=all'
        primary = f'{JAVDB}/v/matching?locale=zh'
        bus = f'{JAVBUS}/IDPC-032'
        fetcher = FakeFetcher({
            search: '<a href="/v/matching"><strong>IDPC-032</strong></a>',
            primary: '''
                <h2 class="title"><strong>IDPC-032</strong>
                  <strong class="current-title">青春的中文標題</strong>
                  <span class="origin-title">青春のタイトル</span>
                </h2>
                <div><strong>簡介:</strong><span class="value">這是中文簡介。</span></div>
            ''',
            bus: '''
                <a class="bigImage" href="/cover.jpg"></a><h3>青春のタイトル</h3>
                <div class="col-md-3 info">
                  <p><span class="header">識別碼:</span> IDPC-032</p>
                  <span class="genre"><a href="/genre/1">苗條</a></span>
                </div>
            ''',
            OFFICIAL: PAGE.replace("FIRST IMPRESSION 197 ", "")
                          .replace('<a>FIRST IMPRESSION</a>', '') + """
                <meta name="description" content="通用網站文案">
            """,
        })
        data = scrape.collect_metadata(fetcher, 'IDPC-032', include_digital=False)
        data["genres"] += ["スレンダー", "アクメ・オーガズム", "未登録の分類"]
        with patch.object(localize, 'load_model', side_effect=AssertionError('catalog text exists')):
            nfo = ET.fromstring(build_nfo(data, [], 'IDPC-032'))
        self.assertEqual(nfo.findtext('title'), 'IDPC-032 青春的中文标题')
        self.assertEqual(nfo.findtext('originaltitle'), '青春のタイトル')
        self.assertEqual(nfo.findtext('plot'), '这是中文简介。')
        self.assertEqual(nfo.findtext('originalplot'), '最初の文章。次の文章。')
        self.assertEqual([e.text for e in nfo.findall('genre')], ['苗条', '高潮', '未登録の分類'])

    def test_r18_text_fills_missing_original_plot_only_for_a_verified_id(self):
        bus = f'{JAVBUS}/SNOS-384'
        dvd = f'{R18}/dvd_id=SNOS-384/json'
        combined = f'{R18}/combined=snos00384/json'
        pages = {
            bus: '<a class="bigImage" href="/cover.jpg"></a><h3>カタログタイトル</h3>',
            dvd: '{"content_id":"snos00384"}',
            combined: '{"content_id":"snos00384","title_ja":"別表記","comment_ja":"元の説明です。"}',
        }
        data = scrape.collect_metadata(FakeFetcher(pages), 'SNOS-384')
        self.assertEqual((data['source'], data['title'], data['plot']),
                         ('javbus+r18', 'カタログタイトル', '元の説明です。'))
        pages[combined] = pages[combined].replace('snos00384', 'snos00385')
        self.assertNotIn('plot', scrape.collect_metadata(FakeFetcher(pages), 'SNOS-384'))

    def test_publisher_and_retailer_supply_separate_dates(self):
        fetcher = FakeFetcher({
            OFFICIAL: PAGE,
            RETAILER: '<tr><th>配信開始日：</th><td><span>2026/11/06</span></td></tr>',
        })
        data = scrape.collect_metadata(fetcher, 'IDPC-032')
        self.assertEqual(data['source'], 'publisher')
        self.assertEqual(data['studio'], 'アイデアポケット')
        self.assertEqual(data['actors'], [{'name': '演者'}])
        self.assertEqual(data['label'], 'ティッシュ')

        def translate(text):
            self.assertNotIn('197', text)
            return '青春的中文标题' if text == '青春のタイトル' else text

        # A stale localized catalog title must not replace the official series number.
        data['title_cn'] = '第一次印象197年'
        with patch.object(localize, 'chinese', side_effect=translate):
            nfo = ET.fromstring(build_nfo(data, [], 'IDPC-032', {
                'minutes': 154, 'duration_seconds': 9289, 'codec_name': 'h264',
            }))
        self.assertEqual(nfo.findtext('title'), 'IDPC-032 FIRST IMPRESSION 197 青春的中文标题')
        self.assertEqual(nfo.findtext('premiered'), '2026-11-06')
        self.assertEqual(nfo.findtext('releasedate'), '2026-11-10')
        self.assertEqual(nfo.findtext('tagline'), '线上配信 2026-11-06 · 实体发行 2026-11-10')
        self.assertEqual(nfo.findtext('runtime'), '154')
        self.assertEqual(nfo.findtext('fileinfo/streamdetails/video/durationinseconds'), '9289')
        self.assertEqual(nfo.findtext('plot'), '最初の文章。次の文章。')
        self.assertEqual(nfo.findtext('originalplot'), '最初の文章。次の文章。')

    def test_catalog_dates_are_not_copied_into_physical_release(self):
        data = {'code': 'IDPC-032', 'title': 'Test', 'release': '2026-11-06'}
        nfo = ET.fromstring(build_nfo(data, [], 'IDPC-032'))
        self.assertEqual(nfo.findtext('premiered'), '2026-11-06')
        self.assertIsNone(nfo.find('releasedate'))
        self.assertEqual(nfo.findtext('tagline'), '目录日期 2026-11-06')

    def test_new_scrape_retries_a_failed_synopsis_sentence_and_keeps_the_original(self):
        first = '海辺の町で育った。'
        left = 'ある日の練習中に、'
        right = 'ひざにけがをした。'
        original = first + '\n' + left + right
        catalog = {'code': 'IDPC-032', 'title': 'Test', 'source': 'publisher', 'plot': original}
        translations = {
            first: '在海边小镇长大。',
            left + right: '受伤，受伤，受伤，受伤。',
            left: '有一天训练时，',
            right: '膝盖受了伤。',
        }

        with TemporaryDirectory() as temp:
            folder = Path(temp, 'IDPC-032')
            folder.mkdir()
            (folder / 'IDPC-032.mp4').touch()
            with (
                patch.object(scrape, 'collect_metadata', return_value=catalog),
                patch.object(scrape, 'probe_video', return_value={}),
                patch.object(localize, 'chinese', side_effect=lambda text: translations.get(text, text)),
            ):
                result, _ = scrape.scrape_one(folder, Mock(), SimpleNamespace(force=False))
            self.assertEqual(result, 'OK')
            for name in ('IDPC-032.nfo', 'movie.nfo'):
                nfo = ET.parse(folder / name)
                self.assertEqual(nfo.findtext('plot'), '在海边小镇长大。\n有一天训练时，膝盖受了伤。')
                self.assertEqual(nfo.findtext('originalplot'), original)

    def test_synopsis_keeps_complete_translated_sentences_when_a_retry_fails(self):
        sentence = '海辺の町で育った。'
        left = 'ある日の練習中に、'
        unresolved = left + 'ひざにけがをした。'
        translations = {sentence: '在海边小镇长大。', left: '有一天训练时，'}
        with patch.object(localize, 'chinese', side_effect=lambda text: translations.get(text, text)) as model:
            self.assertEqual(localize.synopsis_chinese(sentence + unresolved), '在海边小镇长大。')
            model.assert_any_call(left)
            self.assertEqual(localize.synopsis_chinese(sentence + unresolved, allow_partial=False),
                             sentence + unresolved)
            self.assertEqual(localize.synopsis_chinese(unresolved), unresolved)

    def test_deepseek_retranslates_the_whole_synopsis_once_for_all_sidecars(self):
        first = '海辺の町で育った。'
        left = 'ある日の練習中に、'
        right = 'ひざにけがをした。'
        original = first + left + right
        catalog = {'code': 'IDPC-032', 'title': 'Test', 'source': 'publisher', 'plot': original}
        local = {first: '在山村长大。', left: '有一天训练时，', right: '膝盖受了伤。'}
        response = Mock()
        response.read.return_value = json.dumps({
            'translations': ['在海邊小鎮長大。有一天訓練時，膝蓋受了傷。'],
        }).encode()

        with TemporaryDirectory() as temp:
            folder = Path(temp, 'IDPC-032')
            folder.mkdir()
            (folder / 'IDPC-032.mp4').touch()
            token = Path(temp, 'token')
            token.write_text('example', encoding='utf-8')
            with (
                patch.dict('os.environ', {'PRIVATE_METADATA_TRANSLATION_URL': 'http://bridge:7100/translate',
                                          'PRIVATE_METADATA_TRANSLATION_TOKEN_FILE': str(token)}),
                patch.object(scrape, 'collect_metadata', return_value=catalog),
                patch.object(scrape, 'probe_video', return_value={}),
                patch.object(localize, 'chinese', side_effect=lambda text: local.get(text, text)),
                patch.object(localize, 'urlopen', return_value=nullcontext(response)) as request,
            ):
                result, _ = scrape.scrape_one(folder, Mock(), SimpleNamespace(force=False))
            self.assertEqual(result, 'OK')
            request.assert_called_once()
            sent = request.call_args.args[0]
            self.assertEqual(json.loads(sent.data), {'target_language': 'zh', 'texts': [original]})
            self.assertEqual(sent.get_header('Authorization'), 'Bearer example')
            for name in ('IDPC-032.nfo', 'movie.nfo'):
                nfo = ET.parse(folder / name)
                self.assertEqual(nfo.findtext('plot'), '在海边小镇长大。有一天训练时，膝盖受了伤。')
                self.assertEqual(nfo.findtext('originalplot'), original)

    def test_unusable_deepseek_translation_keeps_the_local_result(self):
        good = '海辺の町で育った。'
        failed = 'ひざにけがをした。'
        response = Mock()
        response.read.return_value = json.dumps({
            'translations': ['很抱歉，我无法翻译这段内容。'],
        }).encode()
        with (
            patch.dict('os.environ', {'PRIVATE_METADATA_TRANSLATION_URL': 'http://bridge:7100/translate',
                                      'PRIVATE_METADATA_TRANSLATION_TOKEN_FILE': '/run/test-token'}),
            patch.object(Path, 'read_text', return_value='example'),
            patch.object(localize, 'chinese', side_effect=lambda text: '在海边小镇长大。' if text == good else text),
            patch.object(localize, 'urlopen', return_value=nullcontext(response)),
            self.assertLogs(localize.LOGGER, level='WARNING'),
        ):
            self.assertEqual(localize.synopsis_chinese(good + failed), '在海边小镇长大。')

    def test_title_translation_retries_and_preserves_the_source_on_failure(self):
        source = '青春を舞台に捧げた歌手'
        with patch.object(localize, 'chinese', side_effect=['完全不相关', '把青春献给舞台的歌手。']):
            self.assertEqual(localize.title_chinese(source), '把青春献给舞台的歌手')
        with patch.object(localize, 'chinese', return_value='完全不相关'):
            self.assertEqual(localize.title_chinese(source), source)
        with patch.object(localize, 'chinese', return_value='最强女主角的皮士利和手可乐'):
            title = '最強ヒロインのパイズリと手コキ'
            self.assertEqual(localize.title_chinese(title), title)

    def test_remote_title_fallback_preserves_terms_and_is_shared_by_sidecars(self):
        code = 'SNOS-524'
        source = '新人NO.1 STYLE 雪野緋七の26歳AVデビュー'
        catalog = {'code': code, 'title': source, 'actors': [{'name': '雪野緋七'}], 'source': 'publisher'}
        response = Mock()
        response.read.return_value = json.dumps({
            'translations': [json.dumps({'title': '新人[K1]：[K2][K3]岁出道'}, ensure_ascii=False)],
        }).encode()
        with TemporaryDirectory() as temp:
            folder = Path(temp, code)
            folder.mkdir()
            (folder / f'{code}.mp4').touch()
            token = Path(temp, 'token')
            token.write_text('example', encoding='utf-8')
            with (
                patch.dict('os.environ', {'PRIVATE_METADATA_TRANSLATION_URL': 'http://bridge:7100/translate',
                                          'PRIVATE_METADATA_TRANSLATION_TOKEN_FILE': str(token)}),
                patch.object(localize, 'title_chinese', side_effect=lambda value: value),
                patch.object(localize, 'urlopen', return_value=nullcontext(response)) as request,
                patch.object(scrape, 'collect_metadata', return_value=catalog),
                patch.object(scrape, 'probe_video', return_value={}),
            ):
                status, _ = scrape.scrape_one(folder, Mock(), SimpleNamespace(force=False))
            self.assertEqual(status, 'OK')
            request.assert_called_once()
            self.assertEqual(json.loads(request.call_args.args[0].data), {
                'kind': 'title', 'target_language': 'zh', 'texts': ['新人[K1] [K2]の[K3]歳AVデビュー'],
            })
            for name in ('movie.nfo', f'{code}.nfo'):
                nfo = ET.parse(folder / name)
                self.assertEqual(nfo.findtext('title'), 'SNOS-524 新人NO.1 STYLE：雪野绯七26岁出道')
                self.assertEqual(nfo.findtext('originaltitle'), source)

    def test_title_fallback_rejects_invalid_responses(self):
        source = '26歳のデビュー'
        candidates = (
            '{"title":"出道"}', '{"title":"[K1]岁出道 [K1]"}',
            '{"title":"[K1]岁出道 99"}', '{"title":"[K1]さい出道"}',
            '{"title":"译文：[K1]岁出道"}', '{"title":"我无法翻译[K1]岁出道"}',
            '{"title":"[K1]岁出道","title":"[K1]岁出道"}', '译文不是 JSON',
        )
        for candidate in candidates:
            with (
                self.subTest(candidate=candidate),
                patch.object(localize, 'request_translation', return_value=candidate),
                self.assertLogs(localize.LOGGER, level='WARNING'),
            ):
                self.assertIsNone(localize.translate_title_remote(source, ()))

    def test_title_fallback_preserves_title_glossary_after_normalizing_halfwidth_kana(self):
        response = '{"title":"[K1]的[K2]岁店员"}'
        with patch.object(localize, 'request_translation', return_value=response) as request:
            self.assertEqual(localize.translate_title_remote('ｺﾝｶﾌｪ嬢の18歳', ()), '主题咖啡馆的18岁店员')
        request.assert_called_once_with('[K1]嬢の[K2]歳', title=True)

    def test_title_fallback_retries_one_invalid_response(self):
        values = ('{"title":"出道"}', '{"title":"[K1]岁出道"}')
        with patch.object(localize, 'request_translation', side_effect=values) as request:
            self.assertEqual(localize.translate_title_remote('26歳のデビュー', ()), '26岁出道')
        self.assertEqual(request.call_count, 2)

    def test_title_fallback_is_skipped_when_local_or_catalog_translation_succeeds(self):
        text = '青春のタイトル'
        with (
            patch.object(localize, 'title_chinese', return_value='青春的标题'),
            patch.object(localize, 'request_translation') as request,
        ):
            self.assertEqual(localize.localize_title(text, text, None, (), allow_remote=True), '青春的标题')
            self.assertEqual(localize.localize_title('青春的中文標題', text, None, (), catalog_title=True,
                                                     allow_remote=True), '青春的中文标题')
        request.assert_not_called()

    def test_publisher_rejects_a_different_catalog_number(self):
        page = PAGE.replace('IDPC032</p>', 'IDPC033</p>') + '<p><span>DVD</span>IDPC032</p>'
        self.assertIsNone(fetch_publisher(FakeFetcher({OFFICIAL: page}), 'IDPC-032'))

    def test_probe_runtime_and_unreadable_media_fallback(self):
        media = Path('IDPC-032.mp4')
        payload = {'format': {'duration': '9288.639833'}, 'streams': [
            {'codec_name': 'h264', 'width': 1920, 'height': 1080},
        ]}
        with patch.object(subprocess, 'run', return_value=SimpleNamespace(stdout=json.dumps(payload))):
            self.assertEqual(scrape.probe_video(media), {
                'codec_name': 'h264', 'width': 1920, 'height': 1080, 'minutes': 154,
                'duration_seconds': 9289,
            })
        with patch.object(subprocess, 'run', side_effect=FileNotFoundError):
            self.assertEqual(scrape.probe_video(media), {})

    def test_multiple_videos_get_their_own_runtimes(self):
        with TemporaryDirectory() as temp:
            folder = Path(temp, 'IDPC-032')
            folder.mkdir()
            for name in ('part-1.mp4', 'part-2.mp4'):
                (folder / name).touch()
            catalog = {'code': 'IDPC-032', 'title': 'Test', 'runtime': 150, 'source': 'publisher'}
            with (
                patch.object(scrape, 'collect_metadata', return_value=catalog),
                patch.object(scrape, 'probe_video', side_effect=[{'minutes': 70}, {'minutes': 84}]),
            ):
                result, _ = scrape.scrape_one(folder, Mock(), SimpleNamespace(force=False))
            self.assertEqual(result, 'OK')
            for name, minutes in [('part-1.nfo', '70'), ('part-2.nfo', '84'), ('movie.nfo', '150')]:
                self.assertEqual(ET.parse(folder / name).findtext('runtime'), minutes)


if __name__ == '__main__':
    main()
