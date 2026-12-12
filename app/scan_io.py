"""Run provider I/O in the current task so cancellation and context propagate."""


async def drive(request):
    done, pending = request.step(None, None)
    while not done:
        try:
            result = await pending
        except Exception as error:
            done, pending = request.step(None, error)
        else:
            done, pending = request.step(result, None)
    return pending
