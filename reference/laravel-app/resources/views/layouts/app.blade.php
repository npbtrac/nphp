<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <title>@yield('title', 'Laravel test app') · nphp reference</title>
</head>
<body>
    <nav>
        <a href="{{ route('posts.index') }}">Posts</a>
        @auth
            <a href="{{ route('dashboard') }}">Dashboard</a>
            <form method="POST" action="{{ route('logout') }}">
                @csrf
                <button type="submit">Log out</button>
            </form>
        @else
            <a href="{{ route('login') }}">Log in</a>
            <a href="{{ route('register') }}">Register</a>
        @endauth
    </nav>
    @if (session('status'))
        <x-alert type="success">{{ session('status') }}</x-alert>
    @endif
    <main>
        @yield('content')
    </main>
</body>
</html>
