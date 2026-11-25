"""Read the official FC2 Content Market metadata for a verified product."""

import json
import os
import re
from html import unescape
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.parse import urljoin, urlsplit

from PIL import Image

from .artwork import MIN_IMAGE_EDGE, _load_image, download, referer_for
from .publisher import _date
from .sources import _clean, _same_code, fc2_number


FC2_MARKET = "https://adult.contents.fc2.com"
# Difference hash of FC2's warning image, which can be served with HTTP 200.
FC2_NOTICE_HASH = 0xA5EDE9E1BD9ADADA


def _image_url(base, value):
    if not isinstance(value, str) or not value:
        return None
    try:
        parsed = urlsplit(urljoin(base, unescape(value)))
    except ValueError:
        return None
    host = parsed.hostname or ""
    if parsed.scheme == "https" and parsed.netloc == host and host.endswith(".fc2.com"):
        return parsed.geturl()
    return None


def parse_fc2(page, code):
    number = fc2_number(code)
    if not number:
        return None
    url = f"{FC2_MARKET}/article/{number}/"
    for raw in re.findall(r'<script\b[^>]*\btype=["\']application/ld\+json["\'][^>]*>(.*?)</script>', page, re.S | re.I):
        try:
            product = json.loads(raw)
        except ValueError:
            continue
        if (isinstance(product, dict) and product.get("@type") == "Product"
                and str(product.get("productID")) == number):
            break
    else:
        return None

    title = product.get("name")
    if not isinstance(title, str) or not title.strip():
        return None
    # The product schema sometimes prefixes the title with the same ID.
    title = _clean(title)
    title = re.sub(rf"^FC2[ ._-]*(?:PPV[ ._-]*)?{number}(?![0-9])[ :：-]*", "", title, flags=re.I)
    if not title:
        return None
    data = {"website": url, "source": "fc2", "code": code, "title": title}
    description = product.get("description")
    plot = _clean(description) if isinstance(description, str) else ""
    if not plot or _same_code(plot, code):
        meta = re.search(r'<meta\b(?=[^>]*\bname="description")[^>]*\bcontent="([^"]*)"', page, re.I)
        plot = _clean(meta[1]) if meta else ""
    if plot and not _same_code(plot, code):
        data["plot"] = plot
    image = product.get("image")
    data["cover"] = _image_url(url, image.get("url") if isinstance(image, dict) else image)
    thumbnail = re.search(r'<div\b[^>]*class="items_article_MainitemThumb"[^>]*>(.*?)</div>', page, re.S)
    if thumbnail:
        image = re.search(r'<img\b[^>]*\bsrc="([^"]+)"', thumbnail[1])
        if image:
            data["cover_preview"] = _image_url(url, image[1])
    samples = re.findall(r'<a\b(?=[^>]*\bdata-image-slideshow="sample-images")[^>]*\bhref="([^"]+)"', page)
    data["samples"] = list(dict.fromkeys(image for value in samples if (image := _image_url(url, value))))
    seller = re.search(r'<a\b[^>]*\bdata-article-seller-name\b[^>]*>(.*?)</a>', page, re.S)
    if seller:
        data["studio"] = _clean(seller[1])
    # The date label is localized according to the fetcher's Accept-Language.
    # The product detail block also contains the numeric ID, which has no date.
    details = re.findall(r'<div\b[^>]*class="items_article_softDevice"[^>]*>\s*<p\b[^>]*>(.*?)</p>', page, re.S)
    data["digital_release"] = next((day for value in details if (day := _date(_clean(value)))), None)
    data["genres"] = list(dict.fromkeys(_clean(value) for value in re.findall(
        r'<a\b[^>]*\bdata-article-tag\b[^>]*>(.*?)</a>', page, re.S
    ) if _clean(value)))
    runtime = re.search(r'<p\b[^>]*class="items_article_info"[^>]*>\s*(?:(\d+):)?(\d+):[0-5]\d\s*</p>', page)
    if runtime:
        data["runtime"] = max(1, 60 * int(runtime[1] or 0) + int(runtime[2]))
    return data


def fetch_fc2(fetcher, code):
    number = fc2_number(code)
    if not number:
        return None
    # Other site languages can omit the original description.
    status, page = fetcher.get(f"{FC2_MARKET}/article/{number}/?lang=ja", max_retry=1)
    return parse_fc2(page, code) if status == 200 and page else None


def is_fc2_notice(path):
    image = _load_image(path)
    if image is None:
        return False
    with image, image.convert("L") as gray, gray.resize((9, 8), Image.Resampling.LANCZOS) as scaled:
        pixels = scaled.tobytes()
    signature = sum(
        (pixels[row * 9 + col] > pixels[row * 9 + col + 1]) << (row * 8 + col)
        for row in range(8)
        for col in range(8)
    )
    return (signature ^ FC2_NOTICE_HASH).bit_count() <= 5


def download_fc2_artwork(fetcher, urls, destination, website):
    """Use official FC2 image links without publishing its warning placeholder."""
    with TemporaryDirectory(prefix=".fc2-artwork-", dir=destination.parent) as temp:
        staged = Path(temp, destination.name)
        for url in dict.fromkeys(filter(None, urls)):
            host = urlsplit(url).hostname or ""
            referer = website if host.endswith(".fc2.com") else referer_for(url)
            if download(fetcher, url, staged, referer=referer, min_edge=MIN_IMAGE_EDGE) and not is_fc2_notice(staged):
                os.replace(staged, destination)
                return True
    return False
