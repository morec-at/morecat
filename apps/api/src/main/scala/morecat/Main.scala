package morecat

import zio.*
import zio.http.*

object Main extends ZIOAppDefault:
  private[morecat] val routes = Routes(
    Method.GET / "health" -> handler(Response.ok)
  )

  def run =
    Server.serve(routes).provide(Server.defaultWith(_.binding("127.0.0.1", 8080)))
