# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Synthetic FLAC, Ogg Vorbis, Ogg Opus, WebM, Matroska, extended WAVE and
# non-ftyp QuickTime samples for reference/getid3/golden.sh:
# usage `media-samples.py <out>`. Hand-built container headers over filler,
# not recordings. Deterministic.
import base64
import os
import struct
import sys

out = sys.argv[1]
os.makedirs(out, exist_ok=True)


def put(name, data):
    with open(os.path.join(out, name), 'wb') as f:
        f.write(data)


# Minimal valid 1x1 PNG, GIF and JPEG images for embedded cover tests.
PNG_1X1 = (
    b'\x89PNG\r\n\x1a\n'
    b'\x00\x00\x00\rIHDR\x00\x00\x00\x01\x00\x00\x00\x01\x08\x02\x00\x00\x00\x90wS\xde'
    b'\x00\x00\x00\x0cIDATx\x9cc\xf8\xcf\xc0\x00\x00\x03\x01\x01\x00\x18\xdd\x8d\xb0'
    b'\x00\x00\x00\x00IEND\xaeB`\x82'
)
GIF_1X1 = (
    b'GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff'
    b'!\xf9\x04\x01\x00\x00\x00\x00,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;'
)
JPEG_1X1 = (
    b'\xff\xd8\xff\xe0\x00\x10JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00'
    b'\xff\xc0\x00\x0b\x08\x00\x01\x00\x01\x01\x01\x11\x00\xff\xd9'
)


# FLAC

def flac_block(kind, last, body):
    n = len(body)
    hdr = bytes([kind | (0x80 if last else 0), (n >> 16) & 0xff, (n >> 8) & 0xff, n & 0xff])
    return hdr + body


def flac_streaminfo(rate, channels, bits, samples):
    word = (rate << 44) | ((channels - 1) << 41) | ((bits - 1) << 36) | (samples & 0xfffffffff)
    return b'\x00' * 10 + struct.pack('>Q', word) + b'\x00' * 16


def vorbis_comment(vendor, comments):
    parts = [struct.pack('<I', len(vendor)), vendor, struct.pack('<I', len(comments))]
    for c in comments:
        parts.extend([struct.pack('<I', len(c)), c])
    return b''.join(parts)


def flac_picture(mime, descr, data):
    return (
        struct.pack('>II', 3, len(mime)) + mime
        + struct.pack('>I', len(descr)) + descr
        + b'\x00' * 16
        + struct.pack('>I', len(data)) + data
    )


def flac_file(blocks, audio=b'\xaa' * 200):
    return b'fLaC' + b''.join(blocks) + audio


put(
    'flac-stereo16.flac',
    flac_file([
        flac_block(1, False, b'\x00' * 20),
        flac_block(0, False, flac_streaminfo(44100, 2, 16, 44100)),
        flac_block(4, True, vorbis_comment(b'reference libFLAC 1.4.3', [b'TITLE=Track', b'ARTIST=Band'])),
    ]),
)
put(
    'flac-mono24-frac.flac',
    flac_file([
        flac_block(0, False, flac_streaminfo(48000, 1, 24, 24000)),
        flac_block(4, True, vorbis_comment(b'Lavf62.0.0', [b'ALBUM=Demo'])),
    ]),
)
put(
    'flac-sixch-zerosamples.flac',
    flac_file([
        flac_block(0, False, flac_streaminfo(48000, 6, 24, 0)),
        flac_block(4, True, vorbis_comment(b'0', [])),
    ]),
)
put(
    'flac-picture-png.flac',
    flac_file([
        flac_block(0, False, flac_streaminfo(22050, 1, 16, 22050)),
        flac_block(6, True, flac_picture(b'image/png', b'front', PNG_1X1)),
    ]),
)
put(
    'flac-picture-jpeg.flac',
    flac_file([
        flac_block(0, False, flac_streaminfo(22050, 1, 16, 22050)),
        flac_block(6, True, flac_picture(b'image/jpeg', b'', JPEG_1X1)),
    ]),
)
put(
    'flac-picture-empty-then-gif.flac',
    flac_file([
        flac_block(0, False, flac_streaminfo(22050, 1, 16, 22050)),
        flac_block(6, False, flac_picture(b'image/png', b'', b'')),
        flac_block(6, True, flac_picture(b'image/gif', b'icon', GIF_1X1)),
    ]),
)
put(
    'flac-vorbis-mbp.flac',
    flac_file([
        flac_block(0, False, flac_streaminfo(22050, 1, 16, 22050)),
        flac_block(
            4,
            True,
            vorbis_comment(
                b'enc',
                [b'METADATA_BLOCK_PICTURE=' + base64.b64encode(flac_picture(b'image/png', b'', PNG_1X1))],
            ),
        ),
    ]),
)
put(
    'flac-vorbis-coverart.flac',
    flac_file([
        flac_block(0, False, flac_streaminfo(22050, 1, 16, 22050)),
        flac_block(4, True, vorbis_comment(b'enc', [b'COVERART=' + base64.b64encode(GIF_1X1)])),
    ]),
)
put(
    'flac-seek-app-cue.flac',
    flac_file([
        flac_block(0, False, flac_streaminfo(44100, 1, 16, 44100)),
        flac_block(2, False, b'ATCHpayload'),
        flac_block(3, False, b'\xff' * 18),
        flac_block(5, False, b'\x00' * 396),
        flac_block(1, True, b'\x00' * 16),
    ]),
)
put(
    'flac-picture-url.flac',
    flac_file([
        flac_block(0, False, flac_streaminfo(22050, 1, 16, 22050)),
        flac_block(6, True, flac_picture(b'-->', b'', b'http://example.test/cover.jpg')),
    ]),
)


for name, info in [('high-rate', (1048575, 8, 32, 1 << 35)), ('info-twice', None)]:
    once = flac_block(0, info is not None, flac_streaminfo(*(info or (22050, 1, 16, 22050))))
    put('flac-%s.flac' % name, flac_file([once] if info else [once, flac_block(0, True, once[4:])]))


# A cover WordPress makes sizes of.
corpus = os.path.join(os.path.dirname(os.path.abspath(__file__)), '../../crates/hyscribe-image/tests/corpus')
with open(os.path.join(corpus, 'lossy.webp'), 'rb') as f:
    WEBP = f.read()
put(
    'flac-picture-webp.flac',
    flac_file([
        flac_block(0, False, flac_streaminfo(22050, 1, 16, 22050)),
        flac_block(6, True, flac_picture(b'image/webp', b'', WEBP)),
    ]),
)


# Ogg Vorbis and Ogg Opus

def ogg_page(flags, granule, seqno, segments, body):
    return (
        b'OggS'
        + bytes([0, flags])
        + struct.pack('<QIII', granule, 1, seqno, 0)
        + bytes([len(segments)])
        + bytes(segments)
        + body
    )


def ogg_packet_page(flags, granule, seqno, packet):
    segs = []
    left = len(packet)
    while left >= 255:
        segs.append(255)
        left -= 255
    segs.append(left)
    return ogg_page(flags, granule, seqno, segs, packet)


def vorbis_id(channels, rate, max_br, nom_br, min_br):
    return (
        b'\x01vorbis'
        + struct.pack('<IBIIIIBB', 0, channels, rate, max_br, nom_br, min_br, 0xb8, 1)
    )


def opus_head(version, channels, input_rate):
    return b'OpusHead' + struct.pack('<BBHIHB', version, channels, 312, input_rate, 0, 0)


def ogg_comments(prefix, vendor, comments):
    return prefix + vorbis_comment(vendor, comments) + b'\x01'


put(
    'ogg-vorbis-xiph-vbr.ogg',
    ogg_packet_page(2, 0, 0, vorbis_id(2, 44100, 0, 160000, 0))
    + ogg_packet_page(0, 0, 1, ogg_comments(b'\x03vorbis', b'Xiph.Org libVorbis I', [b'TITLE=VBR']))
    + ogg_packet_page(0, 22050, 2, b'\x55' * 400)
    + ogg_packet_page(4, 44100, 3, b'\x55' * 40),
)
put(
    'ogg-vorbis-xiph-abr.ogg',
    ogg_packet_page(2, 0, 0, vorbis_id(1, 22050, 0xffffffff, 128000, 0))
    + ogg_packet_page(0, 0, 1, ogg_comments(b'\x03vorbis', b'Xiph.Org libVorbis I', []))
    + ogg_packet_page(0, 11025, 2, b'\x55' * 300)
    + ogg_packet_page(4, 22050, 3, b'\x55' * 40),
)
put(
    'ogg-vorbis-encoded-with.ogg',
    ogg_packet_page(2, 0, 0, vorbis_id(1, 44100, 0, 96000, 0))
    + ogg_packet_page(0, 0, 1, ogg_comments(b'\x03vorbis', b'Encoded with Lavf62', []))
    + ogg_packet_page(0, 22050, 2, b'\x55' * 300)
    + ogg_packet_page(4, 44100, 3, b'\x55' * 40),
)
put(
    'ogg-vorbis-sixch.ogg',
    ogg_packet_page(2, 0, 0, vorbis_id(6, 48000, 0, 256000, 0))
    + ogg_packet_page(0, 0, 1, ogg_comments(b'\x03vorbis', b'Lavf', []))
    + ogg_packet_page(0, 24000, 2, b'\x55' * 400)
    + ogg_packet_page(4, 48000, 3, b'\x55' * 40),
)
put(
    'ogg-vorbis-coverart-webp.ogg',
    ogg_packet_page(2, 0, 0, vorbis_id(1, 22050, 0, 64000, 0))
    + ogg_packet_page(0, 0, 1, ogg_comments(b'\x03vorbis', b'Lavf', [b'COVERART=' + base64.b64encode(WEBP)]))
    + ogg_packet_page(4, 22050, 2, b'\x55' * 40),
)
# getID3 stops after 10,000 comments, and counts the rest as audio.
put(
    'ogg-vorbis-comments-10001.ogg',
    ogg_packet_page(2, 0, 0, vorbis_id(1, 44100, 0, 96000, 0))
    + ogg_packet_page(0, 0, 1, ogg_comments(b'\x03vorbis', b'Lavf', [b'A='] * 10001))
    + ogg_packet_page(4, 44100, 2, b'\x55' * 40),
)
# A quality PHP rounds to -0, and one of three tenths.
for name, nominal in [('minus-zero', 63900), ('tenths', 270000)]:
    put(
        'ogg-vorbis-xiph-%s.ogg' % name,
        ogg_packet_page(2, 0, 0, vorbis_id(2, 44100, 0, nominal, 0))
        + ogg_packet_page(0, 0, 1, ogg_comments(b'\x03vorbis', b'Xiph.Org libVorbis I', []))
        + ogg_packet_page(4, 44100, 2, b'\x55' * 300),
    )
mbp_ogg = b'METADATA_BLOCK_PICTURE=' + base64.b64encode(flac_picture(b'image/png', b'cover', PNG_1X1))
c_multi = ogg_comments(
    b'\x03vorbis',
    b'Lavf',
    [b'TITLE=Multi', b'COMMENT=' + b'x' * 60, mbp_ogg, b'ARTIST=Band'],
)
assert len(c_multi) > 255
put(
    'ogg-vorbis-multipage-pic.ogg',
    ogg_packet_page(2, 0, 0, vorbis_id(2, 44100, 0, 128000, 0))
    + ogg_page(0, 0, 1, [255], c_multi[:255])
    + ogg_packet_page(1, 0, 2, c_multi[255:])
    + ogg_packet_page(0, 22050, 3, b'\x55' * 300)
    + ogg_packet_page(4, 44100, 4, b'\x55' * 40),
)
put(
    'ogg-vorbis-coverart.ogg',
    ogg_packet_page(2, 0, 0, vorbis_id(1, 22050, 0, 64000, 0))
    + ogg_packet_page(0, 0, 1, ogg_comments(b'\x03vorbis', b'Lavf', [b'COVERART=' + base64.b64encode(GIF_1X1)]))
    + ogg_packet_page(0, 11025, 2, b'\x55' * 200)
    + ogg_packet_page(4, 22050, 3, b'\x55' * 40),
)
put(
    'ogg-vorbis-no-eos.ogg',
    ogg_packet_page(2, 0, 0, vorbis_id(1, 22050, 0, 64000, 0))
    + ogg_packet_page(0, 0, 1, ogg_comments(b'\x03vorbis', b'Lavf', []))
    + b'\x33' * 33000,
)
put(
    'ogg-opus-stereo.ogg',
    ogg_packet_page(2, 0, 0, opus_head(1, 2, 44100))
    + ogg_packet_page(0, 0, 1, ogg_comments(b'OpusTags', b'libopus 1.5', [b'TITLE=Opus']))
    + ogg_packet_page(0, 48000, 2, b'\xaa' * 600)
    + ogg_packet_page(4, 96000, 3, b'\xbb' * 40),
)
put(
    'ogg-opus-mono-cover.ogg',
    ogg_packet_page(2, 0, 0, opus_head(1, 1, 48000))
    + ogg_packet_page(
        0,
        0,
        1,
        ogg_comments(
            b'OpusTags',
            b'libopus 1.5',
            [b'METADATA_BLOCK_PICTURE=' + base64.b64encode(flac_picture(b'image/jpeg', b'', JPEG_1X1))],
        ),
    )
    + ogg_packet_page(0, 24000, 2, b'\xaa' * 400)
    + ogg_packet_page(4, 48000, 3, b'\xbb' * 40),
)
put(
    'ogg-opus-whatsapp.ogg',
    ogg_packet_page(2, 0, 0, opus_head(1, 1, 16000))
    + ogg_packet_page(0, 0, 1, ogg_comments(b'OpusTags', b'libopus 1.3', []))
    + ogg_packet_page(0, 48000, 2, b'\xaa' * 400)
    + ogg_packet_page(4, 96000, 3, b'\xbb' * 40)
    + ogg_page(4, 0xffffffffffffffff, 4, [], b''),
)
put(
    'ogg-trailing-oggs.ogg',
    ogg_packet_page(2, 0, 0, vorbis_id(1, 44100, 0, 96000, 0))
    + ogg_packet_page(0, 0, 1, ogg_comments(b'\x03vorbis', b'Lavf', []))
    + ogg_packet_page(4, 44100, 2, b'\x22' * 40)
    + b'OggS',
)
put(
    'ogg-speex.ogg',
    ogg_packet_page(2, 0, 0, b'Speex   ' + b'1.2'.ljust(20, b'\0') + b'\0' * 52)
    + ogg_packet_page(0, 0, 1, ogg_comments(b'', b'speex', []))
    + ogg_packet_page(4, 8000, 2, b'\x11' * 40),
)


# WebM and Matroska

def ebml_len(n):
    if n < 0x7f:
        return bytes([0x80 | n])
    if n < 0x3fff:
        return bytes([0x40 | (n >> 8), n & 0xff])
    return bytes([0x20 | (n >> 16), (n >> 8) & 0xff, n & 0xff])


def ebml(eid, body):
    return eid + ebml_len(len(body)) + body


def ebml_hdr(doctype):
    return ebml(b'\x1a\x45\xdf\xa3', ebml(b'\x42\x86', b'\x01') + ebml(b'\x42\x82', doctype))


def mkv_info(scale=1000000, dur=None, date_utc=None):
    parts = [ebml(b'\x2a\xd7\xb1', struct.pack('>Q', scale))]
    if dur is not None:
        parts.append(ebml(b'\x44\x89', struct.pack('>f', dur)))
    if date_utc is not None:
        parts.append(ebml(b'\x44\x61', struct.pack('>Q', date_utc)))
    return ebml(b'\x15\x49\xa9\x66', b''.join(parts))


def mkv_video(num, uid, codec_id, w, h, codec_name=None, codec_private=None):
    parts = [
        ebml(b'\xd7', bytes([num])),
        ebml(b'\x73\xc5', uid),
        ebml(b'\x83', b'\x01'),
        ebml(b'\x86', codec_id),
    ]
    if codec_name is not None:
        parts.append(ebml(b'\x25\x86\x88', codec_name))
    if codec_private is not None:
        parts.append(ebml(b'\x63\xa2', codec_private))
    parts.append(ebml(b'\xe0', ebml(b'\xb0', struct.pack('>H', w)) + ebml(b'\xba', struct.pack('>H', h))))
    return ebml(b'\xae', b''.join(parts))


def mkv_audio(num, uid, codec_id, rate, channels, bit_depth=None, codec_private=None):
    parts = [
        ebml(b'\xd7', bytes([num])),
        ebml(b'\x73\xc5', uid),
        ebml(b'\x83', b'\x02'),
        ebml(b'\x86', codec_id),
    ]
    if codec_private is not None:
        parts.append(ebml(b'\x63\xa2', codec_private))
    asub = [ebml(b'\xb5', struct.pack('>f', rate)), ebml(b'\x9f', bytes([channels]))]
    if bit_depth is not None:
        asub.append(ebml(b'\x62\x64', bytes([bit_depth])))
    parts.append(ebml(b'\xe1', b''.join(asub)))
    return ebml(b'\xae', b''.join(parts))


def mkv_tag(uid, pairs):
    parts = []
    if uid is not None:
        parts.append(ebml(b'\x63\xc0', ebml(b'\x63\xc5', uid)))
    for k, v in pairs:
        parts.append(ebml(b'\x67\xc8', ebml(b'\x45\xa3', k) + ebml(b'\x44\x87', v)))
    return ebml(b'\x73\x73', b''.join(parts))


def mkv_cluster(tc, blocks):
    return ebml(b'\x1f\x43\xb6\x75', ebml(b'\xe7', struct.pack('>I', tc)) + b''.join(blocks))


def mkv_simple_block(track, flags=0, payload=b'\x00' * 16):
    return ebml(b'\xa3', bytes([0x80 | track, 0, 0, flags]) + payload)


put(
    'webm-vp8-opus.webm',
    ebml_hdr(b'webm')
    + ebml(
        b'\x18\x53\x80\x67',
        mkv_info(dur=1000.0)
        + ebml(
            b'\x16\x54\xae\x6b',
            mkv_video(1, b'\x01', b'V_VP8', 320, 240) + mkv_audio(2, b'\x02', b'A_OPUS', 48000.0, 2),
        )
        + mkv_cluster(0, [mkv_simple_block(1), mkv_simple_block(2)]),
    ),
)
vorb_priv = b'\x02\x1e\x0a' + vorbis_id(2, 48000, 0, 128000, 0)
put(
    'webm-vp9-vorbis.webm',
    ebml_hdr(b'webm')
    + ebml(
        b'\x18\x53\x80\x67',
        mkv_info(dur=1000.0)
        + ebml(
            b'\x16\x54\xae\x6b',
            mkv_video(1, b'\x01', b'V_VP9', 640, 360)
            + mkv_audio(2, b'\x02', b'A_VORBIS', 48000.0, 2, codec_private=vorb_priv),
        )
        + mkv_cluster(0, [mkv_simple_block(1), mkv_simple_block(2)]),
    ),
)
put(
    'webm-audio-opus.mka',
    ebml_hdr(b'webm')
    + ebml(
        b'\x18\x53\x80\x67',
        mkv_info(dur=2000.0, date_utc=2000000000)
        + ebml(b'\x16\x54\xae\x6b', mkv_audio(1, b'\x07', b'A_OPUS', 48000.0, 1))
        + ebml(b'\x12\x54\xc3\x67', mkv_tag(b'\x07', [(b'BPS', b'64000')])),
    ),
)
put(
    'webm-no-duration.webm',
    ebml_hdr(b'webm')
    + ebml(
        b'\x18\x53\x80\x67',
        mkv_info(dur=None)
        + ebml(b'\x16\x54\xae\x6b', mkv_video(1, b'\x01', b'V_VP8', 160, 120))
        + mkv_cluster(100, [mkv_simple_block(1)])
        + mkv_cluster(1600, [mkv_simple_block(1)]),
    ),
)
flac_priv = b'fLaC' + flac_block(0, True, flac_streaminfo(44100, 2, 16, 44100))
blk_grp = ebml(b'\xa0', ebml(b'\xa1', b'\x82\x00\x00\x02\x01\x04\x00\x00\x00\x00\x00\x00'))
put(
    'mkv-h264-flac.mkv',
    ebml_hdr(b'matroska')
    + ebml(
        b'\x18\x53\x80\x67',
        mkv_info(dur=1000.0)
        + ebml(
            b'\x16\x54\xae\x6b',
            mkv_video(1, b'\x01', b'V_MPEG4/ISO/AVC', 160, 120)
            + mkv_audio(2, b'\x02', b'A_FLAC', 44100.0, 2, codec_private=flac_priv),
        )
        + mkv_cluster(0, [mkv_simple_block(1), blk_grp]),
    ),
)
bmih = b'\x00' * 16 + b'XVID' + b'\x00' * 20
put(
    'mkv-fourcc-pcm.mkv',
    ebml_hdr(b'matroska')
    + ebml(
        b'\x18\x53\x80\x67',
        mkv_info(dur=1000.0, date_utc=5000000000)
        + ebml(
            b'\x16\x54\xae\x6b',
            mkv_video(1, b'\x01', b'V_MS/VFW/FOURCC', 320, 240, codec_private=bmih)
            + mkv_audio(2, b'\x02', b'A_PCM/INT/LIT', 16000.0, 1, bit_depth=16),
        )
        + mkv_cluster(0, [mkv_simple_block(1), mkv_simple_block(2)]),
    ),
)
att = ebml(
    b'\x19\x41\xa4\x69',
    ebml(
        b'\x61\xa7',
        ebml(b'\x46\x6e', b'cover.jpg') + ebml(b'\x46\x60', b'image/jpeg') + ebml(b'\x46\x5c', JPEG_1X1),
    ),
)
put(
    'mkv-creation-time-cover.mkv',
    ebml_hdr(b'matroska')
    + ebml(
        b'\x18\x53\x80\x67',
        mkv_info(dur=1000.0)
        + ebml(b'\x16\x54\xae\x6b', mkv_video(1, b'\x01', b'V_VP8', 160, 120))
        + ebml(b'\x12\x54\xc3\x67', mkv_tag(None, [(b'CREATION_TIME', b'2026-01-15T12:34:56.000000Z')]))
        + att
        + mkv_cluster(0, [mkv_simple_block(1)]),
    ),
)
wf_pcm = struct.pack('<HHIIHH', 1, 1, 8000, 8000, 1, 8)
put(
    'mkv-acm.mka',
    ebml_hdr(b'matroska')
    + ebml(
        b'\x18\x53\x80\x67',
        mkv_info(dur=1000.0)
        + ebml(b'\x16\x54\xae\x6b', mkv_audio(1, b'\x01', b'A_MS/ACM', 8000.0, 1, codec_private=wf_pcm)),
    ),
)
put(
    'mkv-no-dur-pcm.mka',
    ebml_hdr(b'matroska')
    + ebml(
        b'\x18\x53\x80\x67',
        ebml(b'\x16\x54\xae\x6b', mkv_audio(1, b'\x01', b'A_PCM/INT/LIT', 8000.0, 1, bit_depth=8)),
    ),
)
put(
    'mkv-ac3.mkv',
    ebml_hdr(b'matroska')
    + ebml(
        b'\x18\x53\x80\x67',
        mkv_info(dur=1000.0)
        + ebml(b'\x16\x54\xae\x6b', mkv_audio(1, b'\x01', b'A_AC3', 48000.0, 2))
        + mkv_cluster(0, [mkv_simple_block(1)]),
    ),
)


# Elements that come twice, and masters PHP reads the children of.
tracks_pcm = ebml(b'\x16\x54\xae\x6b', mkv_audio(1, b'\x01', b'A_PCM/INT/LIT', 8000.0, 1, bit_depth=8))
tracks_opus = ebml(b'\x16\x54\xae\x6b', mkv_audio(1, b'\x01', b'A_OPUS', 48000.0, 1))
bps = ebml(b'\x67\xc8', ebml(b'\x45\xa3', b'BPS') + ebml(b'\x44\x87', b'64000'))
targets = [ebml(b'\x63\xc0', ebml(b'\x63\xc5', uid)) for uid in (b'\x01', b'\x02')]
seek = ebml(b'\x4d\xbb', ebml(b'\x53\xab', b'\x16\x54\xae\x6b') + ebml(b'\x53\xac', b'\x40'))
for name, elements in [
    ('tracks-twice', [mkv_info(dur=1000.0), tracks_pcm, tracks_opus]),
    ('targets-twice', [
        mkv_info(dur=1000.0),
        tracks_opus,
        ebml(b'\x12\x54\xc3\x67', ebml(b'\x73\x73', b''.join(targets) + bps)),
    ]),
    ('tags-twice', [
        mkv_info(dur=1000.0),
        tracks_opus,
        ebml(b'\x12\x54\xc3\x67', mkv_tag(b'\x01', [(b'BPS', b'64000')])),
        ebml(b'\x12\x54\xc3\x67', mkv_tag(b'\x02', [(b'BPS', b'32000')])),
    ]),
    ('uid-twice', [
        mkv_info(dur=1000.0),
        ebml(
            b'\x16\x54\xae\x6b',
            mkv_audio(1, b'\x01', b'A_PCM/INT/LIT', 8000.0, 1, bit_depth=8)
            + mkv_audio(2, b'\x01', b'A_OPUS', 48000.0, 2),
        ),
    ]),
    ('info-twice', [mkv_info(dur=1000.0), mkv_info(dur=2000.0), tracks_opus]),
    ('no-blocks', [mkv_info(dur=1000.0), tracks_opus, mkv_cluster(0, [])]),
    ('no-info', [tracks_pcm, mkv_cluster(0, [mkv_simple_block(1)]), mkv_cluster(3000, [mkv_simple_block(1)])]),
    ('whole-scale', [mkv_info(scale=1000000000), tracks_pcm, mkv_cluster(0, [mkv_simple_block(1)]), mkv_cluster(3, [mkv_simple_block(1)])]),
    ('seek-head', [ebml(b'\x11\x4d\x9b\x74', seek), mkv_info(dur=1000.0), tracks_opus]),
    ('picture-tag', [
        mkv_info(dur=1000.0),
        tracks_opus,
        ebml(b'\x12\x54\xc3\x67', mkv_tag(None, [(b'PICTURE', b'text')])),
    ]),
]:
    put('mkv-%s.mka' % name, ebml_hdr(b'matroska') + ebml(b'\x18\x53\x80\x67', b''.join(elements)))


# Extended WAVE

def riff_chunk(cid, body):
    return cid + struct.pack('<I', len(body)) + body + (b'\x00' if len(body) & 1 else b'')


def wav_fmt(tag, channels, rate, bits, extra=b''):
    avg = channels * rate * bits // 8
    return riff_chunk(b'fmt ', struct.pack('<HHIIHH', tag, channels, rate, avg, channels * bits // 8, bits) + extra)


def wav_file(*chunks):
    body = b'WAVE' + b''.join(chunks)
    return b'RIFF' + struct.pack('<I', len(body)) + body


def id3v23(frames):
    body = b''.join(k + struct.pack('>IH', len(v), 0) + v for k, v in frames)
    n = len(body)
    sync = bytes([(n >> 21) & 0x7f, (n >> 14) & 0x7f, (n >> 7) & 0x7f, n & 0x7f])
    return b'ID3\x03\x00\x00' + sync + body


put('wav2-float-6ch.wav', wav_file(wav_fmt(3, 6, 48000, 32), riff_chunk(b'data', b'\x11' * 4800)))
put(
    'wav2-extensible-6ch.wav',
    wav_file(wav_fmt(0xfffe, 6, 48000, 24, b'\x16\x00' + b'\x00' * 22), riff_chunk(b'data', b'\x11' * 3600)),
)
put(
    'wav2-bits-zero.wav',
    wav_file(
        riff_chunk(b'fmt ', struct.pack('<HHIIHH', 0xfffe, 2, 44100, 88200, 4, 0) + b'\x16\x00\x00\x00'),
        riff_chunk(b'data', b'\x22' * 400),
    ),
)
put('wav2-mulaw.wav', wav_file(wav_fmt(7, 1, 8000, 8), riff_chunk(b'data', b'\x22' * 800)))
list_info = b'INFO' + riff_chunk(b'INAM', b'Wave Title\x00') + riff_chunk(b'IART', b'Wave Artist\x00') + riff_chunk(b'ISFT', b'Lavf\x00')
put(
    'wav2-chunks-list.wav',
    wav_file(
        wav_fmt(1, 2, 44100, 16),
        riff_chunk(b'cue ', b'\x00' * 12),
        riff_chunk(b'smpl', b'\x00' * 36),
        riff_chunk(b'cart', b'\x00' * 64),
        riff_chunk(b'bext', b'\x00' * 602),
        riff_chunk(b'LIST', list_info),
        riff_chunk(b'data', b'\x33' * 1764),
    ),
)
apic = b'\x00image/jpeg\x00\x03\x00' + JPEG_1X1
put(
    'wav2-id3-chunk.wav',
    wav_file(
        wav_fmt(1, 1, 22050, 16),
        riff_chunk(b'data', b'\x44' * 2205),
        riff_chunk(b'id3 ', id3v23([(b'TIT2', b'\x00Embedded WAV'), (b'TPE1', b'\x00Tester'), (b'APIC', apic)])),
    ),
)
# No bitrate: getID3 stops before the tag.
put(
    'wav2-zero-bitrate-id3.wav',
    wav_file(
        riff_chunk(b'fmt ', struct.pack('<HHIIHH', 1, 1, 8000, 0, 1, 8)),
        riff_chunk(b'data', b'\x44' * 800),
        riff_chunk(b'id3 ', id3v23([(b'TIT2', b'\x00Unread')])),
    ),
)
tail_pcm = bytearray(b'\x55' * 600)
tail_pcm[-40:-37] = b'TAG'
tail_pcm[-60:-52] = b'APETAGEX'
put('wav2-tag-in-tail.wav', wav_file(wav_fmt(1, 1, 8000, 8), riff_chunk(b'data', bytes(tail_pcm))))


# QuickTime non-ftyp first atom and large first size byte

def qt_atom(name, body):
    return struct.pack('>I', 8 + len(body)) + name + body


mvhd = struct.pack('>I', 0) + struct.pack('>IIII', 0, 0, 1000, 1000) + b'\x00' * 80
put('qt2-mdat-first.mov', qt_atom(b'mdat', b'\x00' * 64) + qt_atom(b'moov', qt_atom(b'mvhd', mvhd)))
put('qt2-free-moov.mov', qt_atom(b'free', b'\x00' * 16) + qt_atom(b'moov', qt_atom(b'mvhd', mvhd)))
put('qt2-moov-first.mov', qt_atom(b'moov', qt_atom(b'mvhd', mvhd)) + qt_atom(b'mdat', b'\x00' * 64))
put('qt2-large-first-mdat.mov', b'\x02\x00\x00\x10mdat' + b'\x00' * 64)
put('qt2-large-first-free.mov', b'\x05\x00\x00\x10free' + b'\x00' * 64)
