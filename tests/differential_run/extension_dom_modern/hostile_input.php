<?php
// Hostile input must give errors, never crashes.

$deep = str_repeat('<div>', 5000) . str_repeat('</div>', 5000);
$document = Dom\HTMLDocument::createFromString($deep, LIBXML_NOERROR);
var_dump(strlen($document->saveHtml()) > 0);
var_dump(count($document->querySelectorAll('div')));

$document = Dom\XMLDocument::createFromString('<root/>');
$root = $document->documentElement;
foreach (["\0", '', ' ', 'a b', '1abc', 'a:b:c'] as $name) {
    try {
        $root->setAttributeNS('urn:x', $name, 'v');
        echo "ok\n";
    } catch (Throwable $exception) {
        echo get_class($exception), ': ', $exception->getMessage(), "\n";
    }
}
foreach (['', '[', ':not(', 'a >', '::before', str_repeat(':is(', 200)] as $selector) {
    try {
        var_dump($document->querySelector($selector));
    } catch (Throwable $exception) {
        echo get_class($exception), ': ', $exception->getMessage(), "\n";
    }
}
try {
    $root->classList->add("a\0b");
} catch (Throwable $exception) {
    echo get_class($exception), ': ', $exception->getMessage(), "\n";
}
try {
    $root->rename('http://www.w3.org/1999/xhtml', 'html');
} catch (Throwable $exception) {
    echo get_class($exception), ': ', $exception->getMessage(), "\n";
}
try {
    $document->appendChild($document->createElement('second'));
} catch (Throwable $exception) {
    echo get_class($exception), ': ', $exception->getMessage(), "\n";
}
$comment = $document->createComment('foobarbaz');
try {
    var_dump($comment->substringData(-1, 2));
    $comment->deleteData(3, -1);
    var_dump($comment->data);
    $comment->insertData(100, 'x');
} catch (Throwable $exception) {
    echo get_class($exception), ': ', $exception->getMessage(), "\n";
}
