<?php
// The ways WordPress 7 and its tests use SimpleXML: oEmbed XML built with
// addChild() and read back through DOM, sitemaps with a default
// namespace, the WXR export read with children('wp', true), admin-ajax
// responses, and the kses test data walked with foreach.

function oembed_create_xml($data, $node = null) {
    if (!is_array($data) || empty($data)) {
        return false;
    }
    if (null === $node) {
        $node = new SimpleXMLElement('<oembed></oembed>');
    }
    foreach ($data as $key => $value) {
        if (is_numeric($key)) {
            $key = 'oembed';
        }
        if (is_array($value)) {
            $item = $node->addChild($key);
            oembed_create_xml($value, $item);
        } else {
            $node->addChild($key, htmlspecialchars((string) $value, ENT_QUOTES));
        }
    }
    return $node->asXML();
}

function parse_oembed_xml($response_body) {
    $dom = new DOMDocument();
    if (!$dom->loadXML($response_body)) {
        return false;
    }
    if (isset($dom->doctype)) {
        return false;
    }
    foreach ($dom->childNodes as $child) {
        if (XML_DOCUMENT_TYPE_NODE === $child->nodeType) {
            return false;
        }
    }
    $xml = simplexml_import_dom($dom);
    if (!$xml) {
        return false;
    }
    $return = new stdClass();
    foreach ($xml as $key => $value) {
        $return->$key = (string) $value;
    }
    return $return;
}

$oembed = oembed_create_xml([
    'version' => '1.0',
    'provider_name' => 'Test & Co <site>',
    'width' => 600,
    'height' => 338,
    'type' => 'rich',
    'html' => '<blockquote class="wp-embedded-content">"quoted" & more</blockquote>',
    'nested' => ['a' => 1, 'b' => ['c' => 'deep'], 'list'],
]);
echo $oembed;
var_dump(parse_oembed_xml($oembed));
var_dump(parse_oembed_xml('<!DOCTYPE html><oembed><a>1</a></oembed>'));
var_dump(@parse_oembed_xml('not xml'));
var_dump(oembed_create_xml([]));

echo "== sitemaps ==\n";
$sitemap_index = new SimpleXMLElement(
    '<?xml version="1.0" encoding="UTF-8" ?>'
    . '<?xml-stylesheet type="text/xsl" href="http://example.org/wp-sitemap-index.xsl" ?>'
    . '<sitemapindex xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" />'
);
foreach ([['loc' => 'http://example.org/wp-sitemap-posts-post-1.xml', 'lastmod' => '2024-01-01T00:00:00+00:00'], ['loc' => 'http://example.org/?a=1&b=2']] as $entry) {
    $sitemap = $sitemap_index->addChild('sitemap');
    foreach ($entry as $name => $value) {
        $sitemap->addChild($name, htmlspecialchars($value, ENT_XML1));
    }
}
echo $sitemap_index->asXML();
$urlset = new SimpleXMLElement('<?xml version="1.0" encoding="UTF-8" ?><urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" />');
$url = $urlset->addChild('url');
$url->addChild('loc', 'http://example.org/hello-world/');
$url->addChild('lastmod', '2024-01-01');
$url->addChild('changefreq', 'weekly');
$url->addChild('priority', '0.5');
echo $urlset->asXML();
$parsed = simplexml_load_string($urlset->asXML());
var_dump(count($parsed->url), (string) $parsed->url->loc, (string) $parsed->url[0]->priority, $parsed->getNamespaces(true), $parsed->getDocNamespaces());
$parsed->registerXPathNamespace('sm', 'http://www.sitemaps.org/schemas/sitemap/0.9');
var_dump(array_map('strval', $parsed->xpath('//sm:loc')));

echo "== export ==\n";
$wxr = <<<'XML'
<?xml version="1.0" encoding="UTF-8" ?>
<rss version="2.0"
	xmlns:excerpt="http://wordpress.org/export/1.2/excerpt/"
	xmlns:content="http://purl.org/rss/1.0/modules/content/"
	xmlns:wfw="http://wellformedweb.org/CommentAPI/"
	xmlns:dc="http://purl.org/dc/elements/1.1/"
	xmlns:wp="http://wordpress.org/export/1.2/"
>
<channel>
	<title>Test Blog</title>
	<wp:wxr_version>1.2</wp:wxr_version>
	<wp:author><wp:author_id>1</wp:author_id><wp:author_login><![CDATA[admin]]></wp:author_login></wp:author>
	<item>
		<title><![CDATA[First post]]></title>
		<dc:creator><![CDATA[admin]]></dc:creator>
		<content:encoded><![CDATA[<p>Hello & welcome</p>]]></content:encoded>
		<wp:post_id>10</wp:post_id>
		<wp:post_type><![CDATA[post]]></wp:post_type>
		<wp:postmeta><wp:meta_key><![CDATA[_thumbnail_id]]></wp:meta_key><wp:meta_value><![CDATA[11]]></wp:meta_value></wp:postmeta>
		<wp:comment><wp:comment_id>3</wp:comment_id><wp:comment_content><![CDATA[Nice]]></wp:comment_content></wp:comment>
		<wp:comment><wp:comment_id>4</wp:comment_id><wp:comment_content><![CDATA[]]></wp:comment_content></wp:comment>
	</item>
	<item>
		<title><![CDATA[Attachment]]></title>
		<wp:post_id>11</wp:post_id>
		<wp:post_type><![CDATA[attachment]]></wp:post_type>
		<wp:attachment_url><![CDATA[http://example.org/image.jpg]]></wp:attachment_url>
	</item>
</channel>
</rss>
XML;
$xml = simplexml_load_string($wxr);
var_dump(count($xml->channel->item));
foreach ($xml->channel->item as $index => $item) {
    $wp = $item->children('wp', true);
    echo $index, ': ', (string) $item->title, ' #', (int) $wp->post_id, ' ', $wp->post_type, ' comments=', count($wp->comment), "\n";
    foreach ($wp->comment as $comment) {
        echo '  comment ', $comment->comment_id, ' [', $comment->comment_content, '] ', empty((string) $comment->comment_content) ? 'empty' : 'set', "\n";
    }
    if (isset($wp->postmeta)) {
        echo '  meta ', $wp->postmeta->meta_key, '=', $wp->postmeta->meta_value, "\n";
    }
    echo '  content ', (string) $item->children('content', true)->encoded, "\n";
    echo '  creator ', (string) $item->children('http://purl.org/dc/elements/1.1/')->creator, "\n";
}
var_dump((string) $xml->channel->item[1]->children('wp', true)->attachment_url);
var_dump((string) $xml->channel->children('wp', true)->author->author_login, $xml->channel->children('wp', true)->wxr_version == '1.2');
var_dump($xml->channel->item[0]->children('wp', true));
var_dump(count($xml->xpath('//wp:comment')));

echo "== ajax ==\n";
$response = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><wp_ajax><response action="dim-comment_5"><comment id="5" position="1"><response_data><![CDATA[ok]]></response_data><supplemental><total>3</total><time>1700000000</time><url><![CDATA[http://example.org/]]></url></supplemental></comment></response></wp_ajax>';
$ajax = simplexml_load_string($response, 'SimpleXMLElement', LIBXML_NOCDATA);
var_dump((string) $ajax->response[0]->comment['id'], (string) $ajax->response['action'], (int) $ajax->response[0]->comment[0]->supplemental[0]->time[0], (int) $ajax->response[0]->comment[0]->supplemental[0]->total[0], (string) $ajax->response->comment->response_data);
var_dump($ajax->response->taxonomy, isset($ajax->response->comment->supplemental->url), $ajax->response->comment->supplemental);
$tag = simplexml_load_string('<?xml version="1.0"?><wp_ajax><response><taxonomy id="7"><response_data><![CDATA[<tr id="tag-7"></tr>]]></response_data><supplemental><noparents><![CDATA[]]></noparents></supplemental></taxonomy></response></wp_ajax>', 'SimpleXMLElement', LIBXML_NOCDATA);
var_dump($tag->response->taxonomy, (string) $tag->response->taxonomy['id'], (string) $tag->response->taxonomy->response_data);

echo "== kses ==\n";
$attacks = simplexml_load_string('<xss><attack><name>XSS Locator</name><code>\';alert(String.fromCharCode(88,83,83))//</code><desc>x</desc><label>Yes</label></attack><attack><name>Character Encoding Example</name><code>See Below</code></attack><attack><name>Null</name><code>perl -e \'print "&lt;IMG SRC=java\0script:alert(\"XSS\")>";\' &gt; out</code></attack></xss>');
foreach ($attacks->attack as $attack) {
    if (in_array((string) $attack->name, ['Character Encoding Example'], true)) {
        continue;
    }
    $code = (string) $attack->code;
    if ('See Below' === $code) {
        continue;
    }
    if (substr($code, 0, 4) === 'perl') {
        $pos = strpos($code, '"') + 1;
        $code = substr($code, $pos, strrpos($code, '"') - $pos);
        $code = str_replace('\0', "\0", $code);
    }
    var_dump($attack->name . ': ' . $code);
}
