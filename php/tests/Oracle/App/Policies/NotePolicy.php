<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Policies;

use Binaryk\LaravelRestify\Tests\Oracle\App\Models\Note;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\User;

/**
 * Anyone reads and writes notes; only admins change or delete them.
 */
class NotePolicy
{
    public function allowRestify(User $user): bool
    {
        return true;
    }

    public function show(User $user, Note $note): bool
    {
        return true;
    }

    public function store(User $user): bool
    {
        return true;
    }

    public function update(User $user, Note $note): bool
    {
        return $user->isAdmin();
    }

    public function delete(User $user, Note $note): bool
    {
        return $user->isAdmin();
    }
}
