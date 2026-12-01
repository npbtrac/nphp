@extends('layouts.app')

@section('title', 'Dashboard')

@section('content')
    <h1>Dashboard</h1>
    <p>Logged in as {{ auth()->user()->name }}</p>
@endsection
