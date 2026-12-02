data "aws_availability_zones" "regional" {
  state = "available"
  filter {
    name   = "zone-type"
    values = ["availability-zone"]
  }
}

locals {
  zones = {
    for index, zone in sort(data.aws_availability_zones.regional.names) :
    zone => index if index < 2
  }
  cidr = "10.42.0.0/16"
}

resource "aws_vpc" "poc" {
  cidr_block           = local.cidr
  enable_dns_support   = true
  enable_dns_hostnames = true
  tags                 = { Name = local.project }

  lifecycle {
    precondition {
      condition     = data.aws_caller_identity.current.account_id == var.expected_account_id
      error_message = "AWS credentials must belong to the dedicated POC account."
    }

    precondition {
      condition     = length(local.zones) == 2
      error_message = "The POC requires two Northern California availability zones."
    }
  }
}

resource "aws_subnet" "public" {
  for_each                = local.zones
  vpc_id                  = aws_vpc.poc.id
  availability_zone       = each.key
  cidr_block              = cidrsubnet(local.cidr, 4, each.value)
  map_public_ip_on_launch = false
  tags                    = { Name = "${local.project}-public-${each.key}" }
}

resource "aws_subnet" "private" {
  for_each          = local.zones
  vpc_id            = aws_vpc.poc.id
  availability_zone = each.key
  cidr_block        = cidrsubnet(local.cidr, 4, each.value + 2)
  tags              = { Name = "${local.project}-private-${each.key}" }
}

resource "aws_subnet" "database" {
  for_each          = local.zones
  vpc_id            = aws_vpc.poc.id
  availability_zone = each.key
  cidr_block        = cidrsubnet(local.cidr, 4, each.value + 4)
  tags              = { Name = "${local.project}-database-${each.key}" }
}

resource "aws_internet_gateway" "poc" {
  vpc_id = aws_vpc.poc.id
}

resource "aws_route_table" "public" {
  vpc_id = aws_vpc.poc.id
}

resource "aws_route" "public" {
  route_table_id         = aws_route_table.public.id
  destination_cidr_block = "0.0.0.0/0"
  gateway_id             = aws_internet_gateway.poc.id
}

resource "aws_route_table_association" "public" {
  for_each       = aws_subnet.public
  subnet_id      = each.value.id
  route_table_id = aws_route_table.public.id
}

resource "aws_eip" "nat" {
  domain = "vpc"
}

resource "aws_nat_gateway" "poc" {
  allocation_id = aws_eip.nat.id
  subnet_id     = values(aws_subnet.public)[0].id
  depends_on    = [aws_internet_gateway.poc]
}

resource "aws_route_table" "private" {
  vpc_id = aws_vpc.poc.id
}

resource "aws_route" "private" {
  route_table_id         = aws_route_table.private.id
  destination_cidr_block = "0.0.0.0/0"
  nat_gateway_id         = aws_nat_gateway.poc.id
}

resource "aws_route_table_association" "private" {
  for_each       = aws_subnet.private
  subnet_id      = each.value.id
  route_table_id = aws_route_table.private.id
}

resource "aws_route_table" "database" {
  vpc_id = aws_vpc.poc.id
}

resource "aws_route_table_association" "database" {
  for_each       = aws_subnet.database
  subnet_id      = each.value.id
  route_table_id = aws_route_table.database.id
}

resource "aws_security_group" "edge" {
  name        = "${local.project}-edge"
  description = "Public HTTPS for the Subtract dashboard"
  vpc_id      = aws_vpc.poc.id
}

resource "aws_security_group" "dashboard" {
  name        = "${local.project}-dashboard"
  description = "Private Subtract dashboard tasks"
  vpc_id      = aws_vpc.poc.id
}

resource "aws_security_group" "database" {
  name        = "${local.project}-database"
  description = "Aurora from trusted POC services only"
  vpc_id      = aws_vpc.poc.id
}

resource "aws_security_group" "relay" {
  name        = "${local.project}-relay"
  description = "Controlled DERP and SSM operator forwarding"
  vpc_id      = aws_vpc.poc.id
}

resource "aws_security_group" "sandbox" {
  name        = "${local.project}-sandbox"
  description = "Nitro sandbox worker nodes"
  vpc_id      = aws_vpc.poc.id
}

resource "aws_security_group" "platform" {
  name        = "${local.project}-platform"
  description = "Trusted EKS platform worker nodes"
  vpc_id      = aws_vpc.poc.id
}

resource "aws_vpc_security_group_ingress_rule" "dashboard_edge" {
  security_group_id            = aws_security_group.dashboard.id
  referenced_security_group_id = aws_security_group.edge.id
  from_port                    = 8080
  to_port                      = 8080
  ip_protocol                  = "tcp"
}

resource "aws_vpc_security_group_ingress_rule" "https_edge" {
  count             = var.enable_public_endpoints ? 1 : 0
  security_group_id = aws_security_group.edge.id
  cidr_ipv4         = "0.0.0.0/0"
  from_port         = 443
  to_port           = 443
  ip_protocol       = "tcp"
}

resource "aws_vpc_security_group_egress_rule" "edge_dashboard" {
  security_group_id            = aws_security_group.edge.id
  referenced_security_group_id = aws_security_group.dashboard.id
  from_port                    = 8080
  to_port                      = 8080
  ip_protocol                  = "tcp"
}

resource "aws_vpc_security_group_ingress_rule" "database_trusted" {
  for_each = {
    dashboard = aws_security_group.dashboard.id
    platform  = aws_security_group.platform.id
    relay     = aws_security_group.relay.id
  }

  security_group_id            = aws_security_group.database.id
  referenced_security_group_id = each.value
  from_port                    = 5432
  to_port                      = 5432
  ip_protocol                  = "tcp"
}

resource "aws_vpc_security_group_egress_rule" "workload" {
  for_each = {
    dashboard = aws_security_group.dashboard.id
    sandbox   = aws_security_group.sandbox.id
    platform  = aws_security_group.platform.id
    relay     = aws_security_group.relay.id
  }

  security_group_id = each.value
  cidr_ipv4         = "0.0.0.0/0"
  ip_protocol       = "-1"
}

resource "aws_vpc_security_group_ingress_rule" "relay" {
  for_each = var.enable_relay_endpoint ? {
    derp = { port = 443, protocol = "tcp" }
    stun = { port = 3478, protocol = "udp" }
  } : {}

  security_group_id = aws_security_group.relay.id
  cidr_ipv4         = "0.0.0.0/0"
  from_port         = each.value.port
  to_port           = each.value.port
  ip_protocol       = each.value.protocol
}
