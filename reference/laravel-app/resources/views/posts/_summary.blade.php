<article>
    <h2><a href="{{ route('posts.show', $post) }}">{{ $post->title }}</a></h2>
    <p>{{ $post->excerpt }} by {{ $post->user->name }}</p>
    @if ($post->tags->isNotEmpty())
        <p>Tags: {{ $post->tags->pluck('name')->join(', ') }}</p>
    @endif
</article>
