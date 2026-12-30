<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Run by alt-golden.sh inside the PHP container: what
// wp_read_image_metadata() makes of the small corpus JPEG ($argv[1]) with
// XMP packets in APP1 segments, for a site locale (the `locale` filter).
// Nothing is written to the database. Prints, tab separated:
//   alt <case> <locale in hex> <APP1 bodies in hex, joined by commas> <result>
// The file is the JPEG's SOI, an APP1 segment of each body, then the rest
// of the JPEG; the result is the serialized metadata in hex, or `error`
// where PHP stopped.

[, $small] = $argv;
define('WP_USE_THEMES', false);
require '/var/www/html/wp-load.php';
require_once ABSPATH . 'wp-admin/includes/image.php';
error_reporting(0);
set_error_handler(fn() => true);

const XAP = "http://ns.adobe.com/xap/1.0/\0";
const RDF = 'http://www.w3.org/1999/02/22-rdf-syntax-ns#';
const IPTC = 'http://iptc.org/std/Iptc4xmpCore/1.0/xmlns/';

// An xmpmeta packet of `$body` between rdf:RDF's tags.
function packet(string $body, string $x = 'adobe:ns:meta/', string $rdf = RDF): string {
	return "<x:xmpmeta xmlns:x=\"$x\"><rdf:RDF xmlns:rdf=\"$rdf\">$body</rdf:RDF></x:xmpmeta>";
}
function desc(string $inner, string $ns = ' xmlns:Iptc4xmpCore="' . IPTC . '"'): string {
	return "<rdf:Description rdf:about=\"\"$ns>$inner</rdf:Description>";
}
function li(string $lang, string $text): string {
	return "<rdf:li xml:lang=\"$lang\">$text</rdf:li>";
}
function alt(string ...$items): string {
	return '<Iptc4xmpCore:AltTextAccessibility><rdf:Alt>' . implode('', $items) . '</rdf:Alt></Iptc4xmpCore:AltTextAccessibility>';
}
function one(string $inner): string {
	return packet(desc($inner));
}

$cases = [];
$add = function (string $name, string $locale, string ...$bodies) use (&$cases) {
	$cases[] = [$name, $locale, array_map(fn($b) => XAP . $b, $bodies)];
};
$raw = function (string $name, string $locale, string ...$bodies) use (&$cases) {
	$cases[] = [$name, $locale, $bodies];
};

// Each language choice.
$add('default-only', 'en_US', one(alt(li('x-default', 'Default text'))));
$add('exact-over-short-and-default', 'en_US', one(alt(li('x-default', 'Default'), li('en', 'Short'), li('en_US', 'Exact'))));
$add('short-over-default', 'en_US', one(alt(li('x-default', 'Default'), li('en', 'Short'))));
$add('short-only', 'en_US', one(alt(li('en', 'Short'))));
$add('other-language-only', 'en_US', one(alt(li('de', 'Deutsch'))));
$add('other-language-and-default', 'en_US', one(alt(li('de', 'Deutsch'), li('x-default', 'Default'))));
$add('exact-empty-falls-to-short', 'en_US', one(alt(li('en_US', ''), li('en', 'Short'))));
$add('exact-zero-falls-to-short', 'en_US', one(alt(li('en_US', '0'), li('en', 'Short'))));
$add('short-zero-falls-to-default', 'en_US', one(alt(li('en', '0'), li('x-default', 'Default'))));
$add('all-zero', 'en_US', one(alt(li('en_US', '0'), li('en', '0'), li('x-default', '0'))));
$add('zero-zero-text', 'en_US', one(alt(li('x-default', '00'))));
$add('zero-point-zero', 'en_US', one(alt(li('x-default', '0.0'))));
$add('space-text', 'en_US', one(alt(li('x-default', ' '))));
$add('first-of-two-exact', 'en_US', one(alt(li('en_US', 'First'), li('en_US', 'Second'))));
$add('first-exact-empty-second-not', 'en_US', one(alt(li('en_US', ''), li('en_US', 'Second'))));
$add('german-exact', 'de_DE', one(alt(li('de_DE', 'Exakt'), li('de', 'Kurz'), li('x-default', 'Default'))));
$add('german-formal-short', 'de_DE_formal', one(alt(li('de', 'Kurz'), li('x-default', 'Default'))));
$add('german-formal-exact', 'de_DE_formal', one(alt(li('de_DE_formal', 'Formell'), li('de', 'Kurz'))));
$add('hyphen-locale', 'zh-cn', one(alt(li('zh-cn', 'Hans'), li('zh', 'Short'))));
$add('locale-case', 'en_us', one(alt(li('en_US', 'Upper'), li('x-default', 'Default'))));
$add('lang-case', 'en_US', one(alt(li('EN', 'Upper'), li('X-Default', 'Default'))));
$add('locale-one-letter', 'e', one(alt(li('e', 'One'), li('x-default', 'Default'))));
$add('locale-two-letters', 'zz', one(alt(li('zz', 'Two'), li('x-default', 'Default'))));
$add('locale-empty', '', one(alt(li('', 'Empty'), li('x-default', 'Default'))));
$add('locale-with-quote', "en'US", one(alt(li("en'US", 'Quoted'), li('en', 'Short'), li('x-default', 'Default'))));
$add('locale-short-with-quote', "e'US", one(alt(li('x-default', 'Default'))));
$add('locale-with-double-quote', 'e"US', one(alt(li('x-default', 'Default'))));
$add('locale-not-ascii', "\xC3\xA9_FR", one(alt(li("\xC3\xA9_FR", 'Accent'), li('x-default', 'Default'))));
$add('locale-cut-in-a-letter', "\xC3\xA9_FR", one(alt(li('x-default', 'Default'))));
$add('no-lang-attribute', 'en_US', one(alt('<rdf:li>No language</rdf:li>')));
$add('empty-alt', 'en_US', one('<Iptc4xmpCore:AltTextAccessibility><rdf:Alt/></Iptc4xmpCore:AltTextAccessibility>'));
$add('seq-not-alt', 'en_US', one('<Iptc4xmpCore:AltTextAccessibility><rdf:Seq>' . li('x-default', 'Seq') . '</rdf:Seq></Iptc4xmpCore:AltTextAccessibility>'));
$add('two-alts', 'en_US', one('<Iptc4xmpCore:AltTextAccessibility><rdf:Alt>' . li('en', 'First') . '</rdf:Alt><rdf:Alt>' . li('x-default', 'Second') . '</rdf:Alt></Iptc4xmpCore:AltTextAccessibility>'));
$add('li-deeper', 'en_US', one('<Iptc4xmpCore:AltTextAccessibility><rdf:Alt><rdf:Bag>' . li('x-default', 'Deep') . '</rdf:Bag></rdf:Alt></Iptc4xmpCore:AltTextAccessibility>'));
$add('plain-text-no-alt', 'en_US', one('<Iptc4xmpCore:AltTextAccessibility>Plain</Iptc4xmpCore:AltTextAccessibility>'));
$add('lang-in-other-namespace', 'en_US', one(alt('<rdf:li xmlns:foo="http://www.w3.org/XML/1998/namespace" foo:lang="x-default">Bound</rdf:li>')));
$add('lang-in-no-namespace', 'en_US', one(alt('<rdf:li lang="x-default">Plain</rdf:li>')));
$add('lang-attribute-spaced', 'en_US', one(alt("<rdf:li xml:lang=\"x-default\n\">Spaced</rdf:li>")));
$add('li-in-other-namespace', 'en_US', one(alt('<foo:li xmlns:foo="urn:foo" xml:lang="x-default">Foreign</foo:li>')));
$add('li-nested-markup', 'en_US', one(alt('<rdf:li xml:lang="x-default">a<b>bold</b>c<!-- gone -->d</rdf:li>')));
$add('li-cdata', 'en_US', one(alt('<rdf:li xml:lang="x-default"><![CDATA[a < b & c]]></rdf:li>')));
$add('li-whitespace', 'en_US', one(alt("<rdf:li xml:lang=\"x-default\">\n  Spaced \n</rdf:li>")));

// Several descriptions and nodes.
$add('second-description', 'en_US', packet(desc('') . desc(alt(li('x-default', 'Second')))));
$add('first-node-without-match', 'en_US', packet(desc(alt(li('de', 'First'))) . desc(alt(li('x-default', 'Second')))));
$add('first-node-empty', 'en_US', packet(desc(alt(li('x-default', ''))) . desc(alt(li('x-default', 'Second')))));
$add('two-nodes-one-description', 'en_US', one(alt(li('de', 'First')) . alt(li('x-default', 'Second'))));
$add('second-rdf', 'en_US', '<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="' . RDF . '"></rdf:RDF><rdf:RDF xmlns:rdf="' . RDF . '">' . desc(alt(li('x-default', 'Later'))) . '</rdf:RDF></x:xmpmeta>');
$add('namespace-on-description', 'en_US', packet('<rdf:Description xmlns:Iptc4xmpCore="' . IPTC . '">' . alt(li('x-default', 'Declared here')) . '</rdf:Description>'));
$add('namespace-on-root', 'en_US', '<x:xmpmeta xmlns:x="adobe:ns:meta/" xmlns:Iptc4xmpCore="' . IPTC . '"><rdf:RDF xmlns:rdf="' . RDF . '"><rdf:Description>' . alt(li('x-default', 'Declared on root')) . '</rdf:Description></rdf:RDF></x:xmpmeta>');
$add('node-in-element', 'en_US', packet(desc('<foo:wrap xmlns:foo="urn:foo">' . alt(li('x-default', 'Too deep')) . '</foo:wrap>')));
$add('two-description-prefix-values', 'en_US', packet(desc(alt(li('x-default', 'One'))) . '<rdf:Description xmlns:Iptc4xmpCore="urn:other">' . alt(li('x-default', 'Other')) . '</rdf:Description>'));

// Other prefixes for the namespaces.
$add('other-iptc-prefix', 'en_US', packet('<rdf:Description xmlns:iptc="' . IPTC . '"><iptc:AltTextAccessibility><rdf:Alt>' . li('x-default', 'Prefix') . '</rdf:Alt></iptc:AltTextAccessibility></rdf:Description>'));
$add('other-rdf-prefix', 'en_US', '<x:xmpmeta xmlns:x="adobe:ns:meta/"><r:RDF xmlns:r="' . RDF . '"><r:Description xmlns:i="' . IPTC . '"><i:AltTextAccessibility><r:Alt><r:li xml:lang="x-default">Prefixes</r:li></r:Alt></i:AltTextAccessibility></r:Description></r:RDF></x:xmpmeta>');
$add('default-namespaces', 'en_US', '<x:xmpmeta xmlns:x="adobe:ns:meta/"><RDF xmlns="' . RDF . '"><Description xmlns:i="' . IPTC . '"><i:AltTextAccessibility><Alt><li xmlns:xml="http://www.w3.org/XML/1998/namespace" xml:lang="x-default">Default ns</li></Alt></i:AltTextAccessibility></Description></RDF></x:xmpmeta>');
$add('wrong-iptc-namespace', 'en_US', packet(desc(alt(li('x-default', 'Wrong')), ' xmlns:Iptc4xmpCore="http://iptc.org/std/Iptc4xmpCore/1.0/xmlns"')));
$add('wrong-rdf-namespace', 'en_US', packet(desc(alt(li('x-default', 'Wrong'))), 'adobe:ns:meta/', 'http://www.w3.org/1999/02/22-rdf-syntax-ns'));
$add('wrong-meta-namespace', 'en_US', packet(desc(alt(li('x-default', 'Wrong'))), 'adobe:ns:meta'));
$add('plus-namespace-lookalike', 'en_US', packet(desc(alt(li('x-default', 'Wrong')), ' xmlns:Iptc4xmpCore="http://iptc.org/std/Iptc4xmpCore/1.0/xmlns/ "')));
$add('local-name-case', 'en_US', packet(desc('<Iptc4xmpCore:alttextaccessibility><rdf:Alt>' . li('x-default', 'Case') . '</rdf:Alt></Iptc4xmpCore:alttextaccessibility>')));

// Attributes in place of elements, and the wrong place.
$add('attribute-not-element', 'en_US', packet('<rdf:Description Iptc4xmpCore:AltTextAccessibility="Attr" xmlns:Iptc4xmpCore="' . IPTC . '"/>'));
$add('xmpmeta-without-rdf', 'en_US', '<x:xmpmeta xmlns:x="adobe:ns:meta/" xmlns:Iptc4xmpCore="' . IPTC . '">' . alt(li('x-default', 'Bare')) . '</x:xmpmeta>');
$add('without-description', 'en_US', packet(alt(li('x-default', 'No description'))));
$add('description-attribute-form', 'en_US', packet('<rdf:Description xmlns:Iptc4xmpCore="' . IPTC . '"><Iptc4xmpCore:AltTextAccessibility xmlns:rdf="' . RDF . '" rdf:parseType="Resource"><rdf:Alt>' . li('x-default', 'Parse type') . '</rdf:Alt></Iptc4xmpCore:AltTextAccessibility></rdf:Description>'));
$add('no-iptc-at-all', 'en_US', packet(desc('')));

// Text: markup, entities, characters.
$add('entity-amp', 'en_US', one(alt(li('x-default', 'Tom &amp; Jerry &lt; &gt; &quot; &apos;'))));
$add('escaped-markup', 'en_US', one(alt(li('x-default', '&lt;b&gt;bold&lt;/b&gt; &lt;script&gt;alert(1)&lt;/script&gt;'))));
$add('escaped-link', 'en_US', one(alt(li('x-default', '&lt;a href="http://example.org/" onclick="x()"&gt;go&lt;/a&gt; &lt;img src=x onerror=y&gt;'))));
$add('escaped-ampersand-twice', 'en_US', one(alt(li('x-default', '&amp;amp; &amp;lt;'))));
$add('char-references', 'en_US', one(alt(li('x-default', '&#65;&#x42;&#233;&#x1F600;'))));
$add('char-reference-nul', 'en_US', one(alt(li('x-default', 'a&#0;b'))));
$add('char-reference-control', 'en_US', one(alt(li('x-default', 'a&#1;b'))));
$add('char-reference-fffe', 'en_US', one(alt(li('x-default', 'a&#xFFFE;b'))));
$add('char-reference-surrogate', 'en_US', one(alt(li('x-default', 'a&#xD800;b'))));
$add('char-reference-tab', 'en_US', one(alt(li('x-default', "a&#9;b&#10;c&#13;d"))));
$add('entity-undeclared', 'en_US', one(alt(li('x-default', 'a&nbsp;b'))));
$add('entity-without-semicolon', 'en_US', one(alt(li('x-default', 'a &amp b'))));
$add('bare-ampersand', 'en_US', one(alt(li('x-default', 'a & b'))));
$add('bare-less-than', 'en_US', one(alt(li('x-default', 'a < b'))));
$add('greater-than-in-text', 'en_US', one(alt(li('x-default', 'a > b ]]> c'))));
$add('utf8-text', 'en_US', one(alt(li('x-default', "Caf\xC3\xA9 \xE2\x82\xAC \xF0\x9F\x98\x80"))));
$add('latin1-text', 'en_US', one(alt(li('x-default', "Caf\xE9"))));
$add('nul-in-text', 'en_US', one(alt(li('x-default', "a\0b"))));
$add('control-in-text', 'en_US', one(alt(li('x-default', "a\x01b"))));
$add('formfeed-in-text', 'en_US', one(alt(li('x-default', "a\x0Cb"))));
$add('del-in-text', 'en_US', one(alt(li('x-default', "a\x7Fb"))));
$add('c1-in-text', 'en_US', one(alt(li('x-default', "a\xC2\x85b"))));
$add('fffe-in-text', 'en_US', one(alt(li('x-default', "a\xEF\xBF\xBEb"))));
$add('overlong-utf8', 'en_US', one(alt(li('x-default', "a\xC0\x80b"))));
$add('surrogate-utf8', 'en_US', one(alt(li('x-default', "a\xED\xA0\x80b"))));
$add('carriage-returns', 'en_US', one(alt(li('x-default', "a\r\nb\rc"))));
$add('long-text', 'en_US', one(alt(li('x-default', str_repeat('Long text ', 500)))));
$add('lone-bom', 'en_US', "\xEF\xBB\xBF" . one(alt(li('x-default', 'After bom'))));
$add('bom-in-text', 'en_US', one(alt(li('x-default', "\xEF\xBB\xBFWith bom"))));

// Broken and unusual XML.
$add('unclosed-li', 'en_US', one(alt('<rdf:li xml:lang="x-default">Open')));
$add('mismatched-tag', 'en_US', one(alt('<rdf:li xml:lang="x-default">Text</rdf:lI>')));
$add('attribute-unquoted', 'en_US', one(alt('<rdf:li xml:lang=x-default>Text</rdf:li>')));
$add('attribute-single-quotes', 'en_US', one(alt("<rdf:li xml:lang='x-default'>Single</rdf:li>")));
$add('attribute-repeated', 'en_US', one(alt('<rdf:li xml:lang="x-default" xml:lang="en">Twice</rdf:li>')));
$add('attribute-repeated-by-namespace', 'en_US', one(alt('<rdf:li xmlns:a="urn:a" xmlns:b="urn:a" a:k="1" b:k="2" xml:lang="x-default">Twice</rdf:li>')));
$add('attribute-lt', 'en_US', one(alt('<rdf:li xml:lang="x-default" note="a<b">Lt</rdf:li>')));
$add('attribute-without-value', 'en_US', one(alt('<rdf:li xml:lang="x-default" flag>Flag</rdf:li>')));
$add('undeclared-prefix-elsewhere', 'en_US', one(alt(li('x-default', 'Fine')) . '<foo:other/>'));
$add('undeclared-prefix-attribute', 'en_US', one(alt('<rdf:li foo:bar="1" xml:lang="x-default">Fine</rdf:li>')));
$add('undeclared-prefix-before', 'en_US', one('<foo:other/>' . alt(li('x-default', 'Fine'))));
$add('undeclared-iptc-prefix', 'en_US', packet('<rdf:Description rdf:about=""><Iptc4xmpCore:AltTextAccessibility><rdf:Alt>' . li('x-default', 'Unbound') . '</rdf:Alt></Iptc4xmpCore:AltTextAccessibility></rdf:Description>'));
$add('xml-prefix-redeclared', 'en_US', one(alt('<rdf:li xmlns:xml="urn:other" xml:lang="x-default">Bad</rdf:li>')));
$add('xmlns-empty-prefix', 'en_US', one(alt('<rdf:li xmlns:q="" xml:lang="x-default">Empty</rdf:li>')));
$add('doctype-inside', 'en_US', one('<!DOCTYPE foo>' . alt(li('x-default', 'Doctype'))));
$add('doctype-with-subset', 'en_US', one('<!DOCTYPE foo [<!ENTITY e "text">]>' . alt(li('x-default', 'Subset &e;'))));
$add('doctype-system-entity', 'en_US', one('<!DOCTYPE foo [<!ENTITY e SYSTEM "file:///etc/hostname">]>' . alt(li('x-default', '&e;'))));
$add('entity-reference-undeclared-name', 'en_US', one(alt(li('x-default', '&e;'))));
$add('processing-instruction', 'en_US', one('<?xpacket end="w"?>' . alt(li('x-default', 'With pi'))));
$add('xml-declaration-inside', 'en_US', one('<?xml version="1.0"?>' . alt(li('x-default', 'Declared'))));
$add('comment-inside', 'en_US', one('<!-- note -->' . alt(li('x-default', 'With comment'))));
$add('comment-double-hyphen', 'en_US', one('<!-- a -- b -->' . alt(li('x-default', 'Bad comment'))));
$add('comment-unterminated', 'en_US', one('<!-- open' . alt(li('x-default', 'Lost'))));
$add('cdata-unterminated', 'en_US', one(alt('<rdf:li xml:lang="x-default"><![CDATA[open</rdf:li>')));
$add('text-after-root', 'en_US', packet(desc(alt(li('x-default', 'Fine')))) . 'trailing');
$add('whitespace-around', 'en_US', "\n  " . packet(desc(alt(li('x-default', 'Spaced')))) . "\n  ");
$add('self-closing-root', 'en_US', '<x:xmpmeta xmlns:x="adobe:ns:meta/"/>');
$add('name-with-digit-first', 'en_US', one('<1bad/>' . alt(li('x-default', 'Fine'))));
$add('name-with-colon-twice', 'en_US', one('<a:b:c xmlns:a="urn:a"/>' . alt(li('x-default', 'Fine'))));
$add('unicode-element-name', 'en_US', one("<\xC3\xA9l/>" . alt(li('x-default', 'Fine'))));
$add('end-tag-with-space', 'en_US', one('<rdf:li xml:lang="x-default">Text</rdf:li >'));
$add('start-tag-spaces', 'en_US', '<x:xmpmeta  xmlns:x = "adobe:ns:meta/" ><rdf:RDF  xmlns:rdf="' . RDF . '" ><rdf:Description  xmlns:Iptc4xmpCore="' . IPTC . '" ><Iptc4xmpCore:AltTextAccessibility ><rdf:Alt ><rdf:li  xml:lang = "x-default" >Spaced</rdf:li ></rdf:Alt ></Iptc4xmpCore:AltTextAccessibility ></rdf:Description ></rdf:RDF ></x:xmpmeta >');
$add('nested-300', 'en_US', one(alt(li('x-default', 'Deep')) . str_repeat('<foo:a xmlns:foo="urn:foo">', 300) . str_repeat('</foo:a>', 300)));
$add('nested-200', 'en_US', one(alt(li('x-default', 'Deep')) . str_repeat('<foo:a xmlns:foo="urn:foo">', 200) . str_repeat('</foo:a>', 200)));
$add('many-descriptions', 'en_US', packet(str_repeat(desc(''), 300) . desc(alt(li('x-default', 'Last')))));
$add('many-attributes', 'en_US', one(alt('<rdf:li ' . implode(' ', array_map(fn($n) => "a$n=\"v\"", range(1, 200))) . ' xml:lang="x-default">Many</rdf:li>')));

// Prefixes the document binds itself, which PHP's XPath takes over
// WordPress's registrations at the node it starts from.
$meta = '<x:xmpmeta xmlns:x="adobe:ns:meta/"';
$root_rdf = '<rdf:RDF xmlns:rdf="' . RDF . '">';
$add('root-binds-rdf-wrongly', 'en_US', $meta . ' xmlns:rdf="urn:wrong">' . $root_rdf . desc(alt(li('x-default', 'Wrong'))) . '</rdf:RDF></x:xmpmeta>');
$add('root-binds-rdf-as-it-uses-it', 'en_US', $meta . ' xmlns:rdf="' . RDF . '"><rdf:RDF>' . desc(alt(li('x-default', 'Right'))) . '</rdf:RDF></x:xmpmeta>');
$add('root-binds-iptc-wrongly', 'en_US', $meta . ' xmlns:Iptc4xmpCore="urn:wrong">' . $root_rdf . desc(alt(li('x-default', 'Wrong'))) . '</rdf:RDF></x:xmpmeta>');
$add('root-binds-iptc-for-its-own-use', 'en_US', $meta . ' xmlns:Iptc4xmpCore="urn:mine">' . $root_rdf . '<rdf:Description xmlns:Iptc4xmpCore="urn:mine">' . alt(li('x-default', 'Mine')) . '</rdf:Description></rdf:RDF></x:xmpmeta>');
$add('root-binds-iptc-wrongly-description-fixes-it', 'en_US', $meta . ' xmlns:Iptc4xmpCore="urn:wrong">' . $root_rdf . desc(alt(li('x-default', 'Fixed'))) . '</rdf:RDF></x:xmpmeta>');
$add('node-rebinds-rdf', 'en_US', packet(desc('<Iptc4xmpCore:AltTextAccessibility xmlns:rdf="urn:other"><rdf:Alt><rdf:li xml:lang="x-default">Rebound</rdf:li></rdf:Alt></Iptc4xmpCore:AltTextAccessibility>')));
$add('node-rebinds-rdf-children-use-another-prefix', 'en_US', packet(desc('<Iptc4xmpCore:AltTextAccessibility xmlns:rdf="urn:other" xmlns:r="' . RDF . '"><r:Alt><r:li xml:lang="x-default">Real</r:li></r:Alt></Iptc4xmpCore:AltTextAccessibility>')));
$real = '<r:Description xmlns:r="' . RDF . '" xmlns:Iptc4xmpCore="' . IPTC . '"';
$add('description-rebinds-rdf', 'en_US', packet($real . ' xmlns:rdf="urn:other"><Iptc4xmpCore:AltTextAccessibility><rdf:Alt><rdf:li xml:lang="x-default">Inherited</rdf:li></rdf:Alt></Iptc4xmpCore:AltTextAccessibility></r:Description>'));
$add('nearest-rebinding-wins', 'en_US', packet($real . ' xmlns:rdf="urn:a"><Iptc4xmpCore:AltTextAccessibility xmlns:rdf="urn:b"><rdf:Alt><rdf:li xml:lang="x-default">Nearest</rdf:li></rdf:Alt></Iptc4xmpCore:AltTextAccessibility></r:Description>'));
$add('farther-rebinding-loses', 'en_US', packet($real . ' xmlns:rdf="urn:a"><Iptc4xmpCore:AltTextAccessibility xmlns:rdf="urn:b"><rdf:Alt xmlns:rdf="urn:a"><rdf:li xml:lang="x-default">Far</rdf:li></rdf:Alt></Iptc4xmpCore:AltTextAccessibility></r:Description>'));
$add('rdf-bound-empty', 'en_US', packet('<rdf:Description xmlns:Iptc4xmpCore="' . IPTC . '" xmlns:rdf="">' . alt(li('x-default', 'Empty')) . '</rdf:Description>'));
$add('xmlns-prefix-declared', 'en_US', one(alt(li('x-default', 'Declared')) . '<a xmlns:xmlns="urn:a"/>'));
$add('xml-prefix-declared-right', 'en_US', one(alt('<rdf:li xmlns:xml="http://www.w3.org/XML/1998/namespace" xml:lang="x-default">Right</rdf:li>')));
$add('attribute-name-digit-first', 'en_US', one(alt('<rdf:li 1a="b" xml:lang="x-default">Digit</rdf:li>')));
$add('name-with-dot-and-hyphen', 'en_US', one('<a-b.c_d/>' . alt(li('x-default', 'Fine'))));
$add('name-with-plus', 'en_US', one('<a+b/>' . alt(li('x-default', 'Plus'))));

// What cuts the packet.
$add('no-end-tag', 'en_US', '<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="' . RDF . '">' . desc(alt(li('x-default', 'Open'))));
$add('no-start-tag', 'en_US', 'rdf:RDF>' . desc(alt(li('x-default', 'Lost'))) . '</x:xmpmeta>');
$add('start-tag-prefix-only', 'en_US', '<x:xmpmetaX xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="' . RDF . '">' . desc(alt(li('x-default', 'Longer name'))) . '</rdf:RDF></x:xmpmetaX></x:xmpmeta>');
$add('end-tag-inside-text', 'en_US', one(alt(li('x-default', 'Before &lt;/x:xmpmeta&gt; after'))));
$add('end-tag-in-comment', 'en_US', '<x:xmpmeta xmlns:x="adobe:ns:meta/"><!-- </x:xmpmeta> --><rdf:RDF xmlns:rdf="' . RDF . '">' . desc(alt(li('x-default', 'Cut'))) . '</rdf:RDF></x:xmpmeta>');
$add('two-packets', 'en_US', one(alt(li('x-default', 'First'))), one(alt(li('x-default', 'Second'))));
$add('first-packet-without-text', 'en_US', packet(desc('')), one(alt(li('x-default', 'Second'))));
$add('stray-end-first', 'en_US', 'stray </x:xmpmeta>', one(alt(li('x-default', 'After the stray end'))));
$add('end-tag-only', 'en_US', 'stray </x:xmpmeta>');
$add('start-tag-only', 'en_US', '<x:xmpmeta xmlns:x="adobe:ns:meta/">');
$add('packet-in-the-middle-of-a-segment', 'en_US', 'xx' . one(alt(li('x-default', 'Inside'))) . 'yy');
$add('start-inside-a-later-segment', 'en_US', 'first segment', one(alt(li('x-default', 'Later segment'))));
$raw('packet-without-the-xap-header', 'en_US', one(alt(li('x-default', 'No header'))));
$add('other-namespace-key', 'en_US', packet(desc('<Iptc4xmpCore:ExtDescrAccessibility><rdf:Alt>' . li('x-default', 'Extended') . '</rdf:Alt></Iptc4xmpCore:ExtDescrAccessibility>')));

$small_bytes = file_get_contents($small);
$dir = sys_get_temp_dir() . '/hs-alt';
@mkdir($dir);
foreach ($cases as [$name, $locale, $bodies]) {
	$file = "$dir/$name.jpg";
	$segments = '';
	foreach ($bodies as $body) {
		$segments .= "\xFF\xE1" . pack('n', strlen($body) + 2) . $body;
	}
	$jpeg = substr($small_bytes, 0, 2) . $segments . substr($small_bytes, 2);
	file_put_contents($file, $jpeg);
	$filter = fn() => $locale;
	add_filter('locale', $filter);
	try {
		$result = bin2hex(serialize(wp_read_image_metadata($file)));
	} catch (Throwable $e) {
		$result = 'error';
	}
	remove_filter('locale', $filter);
	echo "alt\t$name\t", bin2hex($locale), "\t", implode(',', array_map('bin2hex', $bodies)), "\t$result\n";
	unlink($file);
}
rmdir($dir);
