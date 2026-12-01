@extends('layouts.app')

@section('title', 'Blade')

@section('content')
    <p class="escaped">{{ $text }}</p>
    <p class="raw">{!! $html !!}</p>
    @if ($flag)
        <p>Flag is on</p>
    @else
        <p>Flag is off</p>
    @endif
    <ul>
        @foreach ($items as $item)
            <li>{{ $loop->iteration }}. {{ $item }}@if ($loop->last) (last)@endif</li>
        @endforeach
    </ul>
    <x-alert type="warning" id="note">Careful</x-alert>
@endsection
