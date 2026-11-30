@extends('layouts.app')

@section('content')
    <form method="POST" action="/csrf">
        @csrf
        <button type="submit">Send</button>
    </form>
@endsection
