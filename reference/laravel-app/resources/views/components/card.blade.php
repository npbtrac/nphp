@props(['footer' => null])
<section {{ $attributes->class(['card']) }}>
    <h2>{{ $title }}</h2>
    <div class="card-body">{{ $slot }}</div>
    @if ($footer)
        <footer>{{ $footer }}</footer>
    @endif
</section>
