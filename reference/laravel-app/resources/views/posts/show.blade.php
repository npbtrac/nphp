@extends('layouts.app')

@section('title', $post->title)

@section('content')
    <x-card class="post">
        <x-slot:title>{{ $post->title }}</x-slot:title>
        {{ $post->body }}
        <x-slot:footer>{{ $post->status->label() }}</x-slot:footer>
    </x-card>
@endsection
